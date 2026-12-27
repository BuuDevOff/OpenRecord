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
//! The words come from the catalog (ADR-0118, ADR-0207): the panel keeps
//! the report and the causes the ports gave, and says them in the
//! language it is drawn in.
//!
//! What the other panels choose from is read with the report: the
//! playback devices (`monitor_device.rs`, `audio_outputs.rs`) and what
//! can be captured (`audio_inputs.rs`).

use crate::views::settings::page::{section_title, settings_panel};
use std::rc::Rc;
use std::time::Duration;

use gpui::{div, prelude::*, AnyElement, Context, Div, FontWeight, SharedString};
use openrecord_application::ports::audio::BufferSize;
use openrecord_application::ports::audio_device_settings::{
    AudioDeviceReport, AudioDeviceSettings, BufferChoice, InputDevice, InputDeviceState,
    MonitorReport, PlaybackDevice,
};
use openrecord_application::ports::audio_engine::SourceKey;
use openrecord_application::services::audio_plan::monitoring::{
    FeedbackReason, MutedMonitorFeed, PathLatency,
};

use super::audio_plugins;
use super::page::{error_note, note};
use super::{SettingsCategory, SettingsView};
use crate::components::{choice, OnChange};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, line_height, px, spacing};

/// How often the report is read again while the page is shown.
pub(super) const DEVICE_POLL: Duration = Duration::from_secs(1);

/// The panel's title, which Settings search finds.
pub(super) const TITLE: Key = Key::AudioDevicesTitle;

/// One read of what can be captured per this many reads of the report:
/// it asks the system for the applications playing sound too.
const OFFERS_EVERY: u32 = 5;

/// What the Devices panel holds between frames.
#[derive(Debug, Default)]
pub(super) struct DeviceSection {
    /// The last report, or the port's cause when there is none; `None`
    /// until first read.
    report: Option<Result<AudioDeviceReport, String>>,
    /// A read runs, or is due: the poll is alive.
    polling: bool,
    /// Which poll is the live one: a poll whose number is no longer this
    /// one stops at its next tick.
    generation: u64,
    /// A buffer size is being set.
    saving: bool,
    /// The port's cause when the last buffer size was not set.
    problem: Option<String>,
    /// The active playback devices, or the port's cause when they could
    /// not be listed; `None` until first read.
    pub(super) playback: Option<Result<Vec<PlaybackDevice>, String>>,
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

    /// Why there is no report, in English.
    #[cfg(test)]
    pub(super) fn unavailable(&self) -> Option<String> {
        self.report
            .as_ref()
            .and_then(|report| report.as_ref().err())
            .map(|cause| read_failed(cause, Language::English))
    }

    /// Why the last buffer size was not set, in English.
    #[cfg(test)]
    pub(super) fn problem(&self) -> Option<String> {
        self.problem
            .as_deref()
            .map(|cause| not_changed(cause, Language::English))
    }
}

/// The state of an input in a word, and what it means, in `language`.
pub(super) fn state_words(
    state: InputDeviceState,
    language: Language,
) -> (&'static str, &'static str) {
    let (word, meaning) = match state {
        InputDeviceState::Opening => (Key::AudioDevicesStateOpening, Key::AudioDevicesMeansOpening),
        InputDeviceState::Present => (Key::AudioDevicesStatePresent, Key::AudioDevicesMeansPresent),
        InputDeviceState::Reconnecting => (
            Key::AudioDevicesStateReconnecting,
            Key::AudioDevicesMeansReconnecting,
        ),
        InputDeviceState::Gone => (Key::AudioDevicesStateGone, Key::AudioDevicesMeansGone),
    };
    (text(word, language), text(meaning, language))
}

/// A duration in milliseconds, to a tenth, with the decimal mark of
/// `language`.
pub(super) fn millis(duration: Duration, language: Language) -> String {
    let said = format!("{:.1} ms", duration.as_secs_f64() * 1_000.0);
    match language {
        Language::English => said,
        Language::French => said.replace('.', ","),
    }
}

/// A buffer size as an option of the choice: its frames and how long
/// they last.
pub(super) fn buffer_label(size: BufferSize, language: Language) -> String {
    format!("{} ({})", size.frames, millis(size.duration(), language))
}

/// The line about an input's buffer: the size in use, or why none can
/// be chosen.
pub(super) fn buffer_words(choice: &BufferChoice, language: Language) -> String {
    match choice {
        BufferChoice::Offered {
            current, default, ..
        } => {
            let label = buffer_label(*current, language);
            let key = if Some(*current) == *default {
                Key::AudioDevicesBufferDefault
            } else {
                Key::AudioDevicesBuffer
            };
            fill(key, language, &[("size", &label)])
        }
        BufferChoice::Refused(reason) => fill(
            Key::AudioDevicesBufferRefused,
            language,
            &[("reason", &reason.to_string())],
        ),
    }
}

/// The line about an input's path to the monitor.
pub(super) fn latency_words(latency: Option<&PathLatency>, language: Language) -> String {
    let Some(latency) = latency else {
        return text(Key::AudioDevicesNotMonitored, language).to_owned();
    };
    let ms = |duration| millis(duration, language);
    let input = latency.input.map_or_else(
        || text(Key::AudioDevicesInputNotOpen, language).to_owned(),
        ms,
    );
    let processing = if latency.effects.is_zero() {
        ms(latency.processing)
    } else {
        fill(
            Key::AudioDevicesProcessingWithEffects,
            language,
            &[
                ("processing", &ms(latency.processing)),
                ("effects", &ms(latency.effects)),
            ],
        )
    };
    let mut words = match (latency.total(), latency.output) {
        (Some(total), Some(output)) => fill(
            Key::AudioDevicesLatency,
            language,
            &[
                ("total", &ms(total)),
                ("input", &input),
                ("processing", &processing),
                ("output", &ms(output)),
            ],
        ),
        _ => fill(
            Key::AudioDevicesLatencyAtLeast,
            language,
            &[
                (
                    "total",
                    &ms(latency.input.unwrap_or_default() + latency.processing),
                ),
                ("input", &input),
                ("processing", &processing),
            ],
        ),
    };
    if latency.input_late {
        words.push(' ');
        words.push_str(text(Key::AudioDevicesInputLate, language));
    }
    words
}

/// Why a source is kept off the monitor, in words.
pub(super) fn feedback_words(reason: FeedbackReason, language: Language) -> &'static str {
    let key = match reason {
        FeedbackReason::LoopbackOfMonitorOutput => Key::AudioDevicesFeedbackLoopback,
        FeedbackReason::SamePhysicalDevice => Key::AudioDevicesFeedbackSameDevice,
    };
    text(key, language)
}

/// The name of `source` in `report`, or a stand-in when it is not one of
/// its inputs.
fn source_name(report: &AudioDeviceReport, source: SourceKey, language: Language) -> String {
    report.label(source).map_or_else(
        || text(Key::AudioDevicesAnotherInput, language).to_owned(),
        str::to_owned,
    )
}

/// The sentences of one muted feed: one per source that caused it, then
/// the other sources it carried, which the monitor no longer hears
/// through it.
pub(super) fn refusal_words(
    report: &AudioDeviceReport,
    feed: &MutedMonitorFeed,
    language: Language,
) -> Vec<String> {
    let mut lines: Vec<String> = feed
        .causes
        .iter()
        .map(|risk| {
            fill(
                Key::AudioDevicesKeptOff,
                language,
                &[
                    ("name", &risk.label),
                    ("reason", feedback_words(risk.reason, language)),
                ],
            )
        })
        .collect();
    if !feed.also_silenced.is_empty() {
        let names: Vec<String> = feed
            .also_silenced
            .iter()
            .map(|source| source_name(report, *source, language))
            .collect();
        let key = if names.len() == 1 {
            Key::AudioDevicesSharesOne
        } else {
            Key::AudioDevicesSharesMany
        };
        lines.push(fill(key, language, &[("names", &names.join(", "))]));
    }
    lines
}

/// The line about the monitor's own device.
pub(super) fn monitor_words(monitor: &MonitorReport, language: Language) -> String {
    match monitor {
        MonitorReport::Off => text(Key::AudioDevicesMonitorOff, language).to_owned(),
        MonitorReport::On {
            output: Some(size), ..
        } => fill(
            Key::AudioDevicesMonitorBuffer,
            language,
            &[("size", &buffer_label(*size, language))],
        ),
        MonitorReport::On { output: None, .. } => {
            text(Key::AudioDevicesMonitorNoBuffer, language).to_owned()
        }
        MonitorReport::Unusable(reason) => fill(
            Key::AudioDevicesMonitorUnusable,
            language,
            &[("reason", &reason.to_string())],
        ),
    }
}

/// The lines under an input's name: its state, its buffer and its path
/// to the monitor; its state alone while its device is gone, which has
/// neither.
pub(super) fn input_lines(input: &InputDevice, language: Language) -> Vec<String> {
    let (_, meaning) = state_words(input.state, language);
    if input.state == InputDeviceState::Gone {
        return vec![meaning.to_owned()];
    }
    let shared = input.shared.map(|shared| {
        let runs_at = buffer_label(shared.runs_at, language);
        let other = buffer_label(shared.other, language);
        fill(
            Key::AudioDevicesBufferShared,
            language,
            &[("size", &runs_at), ("other", &other)],
        )
    });
    [meaning.to_owned(), buffer_words(&input.buffer, language)]
        .into_iter()
        .chain(shared)
        .chain([latency_words(input.monitor_latency.as_ref(), language)])
        .collect()
}

/// Every refusal of `report`, in words.
pub(super) fn refusal_lines(report: &AudioDeviceReport, language: Language) -> Vec<String> {
    match &report.monitor {
        MonitorReport::On { refused, .. } => refused
            .iter()
            .flat_map(|feed| refusal_words(report, feed, language))
            .collect(),
        MonitorReport::Off | MonitorReport::Unusable(_) => Vec::new(),
    }
}

/// The report of `devices`, or the port's cause when there is none.
fn read_report(devices: &dyn AudioDeviceSettings) -> Result<AudioDeviceReport, String> {
    devices.report().map_err(|error| error.to_string())
}

/// Why the report could not be read, from the port's `cause`.
fn read_failed(cause: &str, language: Language) -> String {
    fill(Key::AudioDevicesReadFailed, language, &[("error", cause)])
}

/// Why a buffer size was not set, from the port's `cause`.
fn not_changed(cause: &str, language: Language) -> String {
    fill(
        Key::AudioDevicesBufferNotChanged,
        language,
        &[("error", cause)],
    )
}

impl SettingsView {
    /// Read the device report now and once every [`DEVICE_POLL`] while
    /// the Audio page is shown. Does nothing while a poll is alive.
    pub(super) fn poll_audio_devices(&mut self, cx: &mut Context<'_, Self>) {
        if self.audio_devices.polling {
            return;
        }
        let Some((devices, offers, routing, playback)) =
            cx.try_global::<UiServices>().map(|services| {
                (
                    std::sync::Arc::clone(&services.audio_devices),
                    std::sync::Arc::clone(&services.audio_inputs),
                    services.audio.routing.clone(),
                    std::sync::Arc::clone(&services.playback_devices),
                )
            })
        else {
            return;
        };
        self.audio_devices.polling = true;
        let generation = self.audio_devices.generation;
        cx.spawn(async move |this, cx| {
            let mut reads = 0_u32;
            loop {
                let source = std::sync::Arc::clone(&devices);
                let playback = std::sync::Arc::clone(&playback);
                let (offers, routing) = (std::sync::Arc::clone(&offers), routing.clone());
                let list_offers = reads.is_multiple_of(OFFERS_EVERY);
                reads = reads.wrapping_add(1);
                let (report, playback, offered, plugins) = cx
                    .background_executor()
                    .spawn(async move {
                        (
                            read_report(source.as_ref()),
                            playback.playback_devices().map_err(|e| e.to_string()),
                            list_offers.then(|| offers.offers().map_err(|e| e.to_string())),
                            audio_plugins::read(routing.as_deref(), offers.as_ref()),
                        )
                    })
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
                        if view.audio_inputs.plugins != plugins {
                            view.audio_inputs.plugins = plugins;
                            cx.notify();
                        }
                        if view.audio_devices.playback.as_ref() != Some(&playback) {
                            view.audio_devices.playback = Some(playback);
                            cx.notify();
                        }
                        if offered.is_some() && view.audio_inputs.offers != offered {
                            view.audio_inputs.offers = offered;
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
                view.audio_devices.problem = result.err().map(|error| error.to_string());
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
        let language = locale::language(cx);
        let mut panel = settings_panel(palette)
            .child(section_title(text(TITLE, language), None, palette))
            .child(note(text(Key::AudioDevicesCaption, language), palette));
        let report = match &self.audio_devices.report {
            None => return panel.child(note(text(Key::AudioDevicesReading, language), palette)),
            Some(Err(cause)) => return panel.child(note(read_failed(cause, language), palette)),
            Some(Ok(report)) => report.clone(),
        };
        panel = panel.child(note(monitor_words(&report.monitor, language), palette));
        for input in &report.inputs {
            panel = panel.child(self.input_row(input, palette, cx));
        }
        let refusals = refusal_lines(&report, language);
        if !refusals.is_empty() {
            panel = panel.child(
                div()
                    .pt(px(spacing::S))
                    .font_weight(FontWeight::MEDIUM)
                    .child(text(Key::AudioDevicesRefusedTitle, language)),
            );
            for line in refusals {
                panel = panel.child(div().child(line));
            }
        }
        if let Some(cause) = &self.audio_devices.problem {
            panel = panel.child(error_note(
                "audio-devices-error",
                not_changed(cause, language),
                palette,
            ));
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
        let language = locale::language(cx);
        let (state, _) = state_words(input.state, language);
        let mut label = div().flex().flex_col().flex_1().min_w(px(180.0)).child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .line_height(px(line_height::BODY))
                .child(fill(
                    Key::AudioDevicesInputState,
                    language,
                    &[("name", &input.label), ("state", state)],
                )),
        );
        for line in input_lines(input, language) {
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
        let language = locale::language(cx);
        let labels: Vec<SharedString> = sizes
            .iter()
            .map(|size| SharedString::from(buffer_label(*size, language)))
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
            choice(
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
