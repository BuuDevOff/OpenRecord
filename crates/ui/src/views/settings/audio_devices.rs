//! What the Audio page knows of the devices (TASK.md 6.10b, ADR-0113):
//! each input's device state, the buffer size its device takes and the
//! latency of its path to the monitor, said on the source's own row
//! (ADR-0427), and what the feedback guard keeps off the monitor, said
//! under Listening.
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

use std::rc::Rc;
use std::time::Duration;

use gpui::{div, prelude::*, AnyElement, Context, Div, FontWeight, SharedString};
use openrecord_application::ports::audio::{BufferSize, BufferSizeError};
use openrecord_application::ports::audio_device_settings::{
    AudioDeviceReport, AudioDeviceSettings, BufferChoice, InputDevice, InputDeviceState,
    MonitorReport, PlaybackDevice,
};
use openrecord_application::ports::audio_engine::SourceKey;
use openrecord_application::services::audio_plan::monitoring::{
    FeedbackReason, MutedMonitorFeed, PathLatency,
};
use openrecord_domain::audio_routing::{Input, InputKind};

use super::audio_plugins;
use super::page::{error_note, note};
use super::{SettingsCategory, SettingsView};
use crate::components::{choice, icon, IconName, OnChange};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, icon_size, line_height, px, spacing};

/// How often the report is read again while the page is shown.
pub(super) const DEVICE_POLL: Duration = Duration::from_secs(1);

/// One read of what can be captured per this many reads of the report:
/// it asks the system for the applications playing sound too.
const OFFERS_EVERY: u32 = 5;

/// What the page holds of the devices between frames.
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

/// What is wrong with the device of an input, in `language`; `None` while
/// its sound comes in.
pub(super) fn state_words(state: InputDeviceState, language: Language) -> Option<&'static str> {
    let key = match state {
        InputDeviceState::Present => return None,
        InputDeviceState::Opening => Key::AudioDevicesMeansOpening,
        InputDeviceState::Reconnecting => Key::AudioDevicesMeansReconnecting,
        InputDeviceState::Gone => Key::AudioDevicesMeansGone,
    };
    Some(text(key, language))
}

/// A duration in milliseconds, to a tenth, with the decimal mark of
/// `language`.
pub(super) fn millis(duration: Duration, language: Language) -> String {
    let said = format!("{:.1} ms", duration.as_secs_f64() * 1_000.0);
    match language {
        Language::English => said,
        Language::French | Language::Portuguese => said.replace('.', ","),
    }
}

/// A buffer size as an option of the choice: its frames and how long
/// they last.
pub(super) fn buffer_label(size: BufferSize, language: Language) -> String {
    format!("{} ({})", size.frames, millis(size.duration(), language))
}

/// Why no buffer can be chosen, unless the device only does not say which
/// it takes, as most applications and playback devices do not.
pub(super) fn refused_buffer(choice: &BufferChoice, language: Language) -> Option<String> {
    match choice {
        BufferChoice::Offered { .. } | BufferChoice::Refused(BufferSizeError::RangeUnknown) => None,
        BufferChoice::Refused(reason) => Some(fill(
            Key::AudioDevicesBufferRefused,
            language,
            &[("reason", &reason.to_string())],
        )),
    }
}

/// The line about an input's path to the monitor.
pub(super) fn latency_words(latency: &PathLatency, language: Language) -> String {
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

/// The line about the monitor's own device; `None` while it plays on
/// none, since nothing is listened to.
pub(super) fn monitor_words(monitor: &MonitorReport, language: Language) -> Option<String> {
    Some(match monitor {
        MonitorReport::Off => return None,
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
    })
}

/// The lines about the device of a source, under its controls: what is
/// wrong with it, its buffer when that needs a word, and how late it is
/// heard. None for a device that is there and not listened to.
pub(super) fn input_lines(input: &InputDevice, language: Language) -> Vec<String> {
    let state = state_words(input.state, language).map(str::to_owned);
    if input.state == InputDeviceState::Gone {
        return state.into_iter().collect();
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
    let latency = input.monitor_latency.as_ref();
    state
        .into_iter()
        .chain(refused_buffer(&input.buffer, language))
        .chain(shared)
        .chain(latency.map(|latency| latency_words(latency, language)))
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

    /// What the page says of the device of `input`: its buffer choice and
    /// the lines about it. Empty for one it knows nothing of.
    pub(super) fn device_details(
        &mut self,
        input: &Input,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<Div> {
        let language = locale::language(cx);
        let Some(Ok(report)) = &self.audio_devices.report else {
            return Vec::new();
        };
        let source = SourceKey(input.id.get());
        let Some(device) = report.inputs.iter().find(|i| i.source == source).cloned() else {
            return Vec::new();
        };
        let missing = device.state == InputDeviceState::Gone;
        let closed = matches!(input.kind, InputKind::Application { .. });
        let mut details: Vec<Div> = Vec::new();
        if let Some(control) = self.buffer_control(&device, &input.name, palette, cx) {
            let label = div()
                .flex_none()
                .text_size(px(font_size::CAPTION))
                .text_color(palette.text_muted)
                .child(text(Key::AudioDevicesBufferLabel, language));
            details.push(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(spacing::S))
                    .child(label)
                    .child(control),
            );
        }
        // An application that is closed is no error: it comes back.
        let trouble = missing && !closed;
        let lines = if missing && closed {
            vec![text(Key::AudioDevicesMeansClosed, language).to_owned()]
        } else {
            input_lines(&device, language)
        };
        for (place, line) in lines.into_iter().enumerate() {
            let warned = trouble && place == 0;
            let color = if warned {
                palette.error_text
            } else {
                palette.text_faint
            };
            details.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(spacing::XS))
                    .text_size(px(font_size::CAPTION))
                    .line_height(px(line_height::CAPTION))
                    .text_color(color)
                    .children(warned.then(|| icon(IconName::Warning, icon_size::SM, color)))
                    .child(div().flex_1().min_w_0().child(line)),
            );
        }
        details
    }

    /// What the page says of the device the user listens on, and of what
    /// cannot be heard on it.
    pub(super) fn listening_details(&self, palette: &Palette, language: Language) -> Vec<Div> {
        let report = match &self.audio_devices.report {
            None => return Vec::new(),
            Some(Err(cause)) => return vec![note(read_failed(cause, language), palette)],
            Some(Ok(report)) => report,
        };
        let words = monitor_words(&report.monitor, language);
        let mut details: Vec<Div> = words
            .into_iter()
            .map(|words| note(words, palette))
            .collect();
        let refusals = refusal_lines(report, language);
        if !refusals.is_empty() {
            let title = text(Key::AudioDevicesRefusedTitle, language);
            details.push(div().font_weight(FontWeight::MEDIUM).child(title));
            details.extend(refusals.into_iter().map(|line| note(line, palette)));
        }
        details
    }

    /// The last buffer size that was refused, in words.
    pub(super) fn buffer_problem(&self, palette: &Palette, language: Language) -> Option<Div> {
        let cause = self.audio_devices.problem.as_ref()?;
        let said = not_changed(cause, language);
        Some(div().child(error_note("audio-devices-error", said, palette)))
    }

    /// The buffer sizes of an input's device, as a segmented choice; none
    /// when the device offers no choice.
    fn buffer_control(
        &mut self,
        input: &InputDevice,
        name: &str,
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
            .aria_label(fill(
                Key::AudioDevicesBufferName,
                language,
                &[("name", name)],
            ))
            .into_any_element(),
        )
    }
}

#[cfg(test)]
#[path = "audio_devices_tests.rs"]
mod tests;
