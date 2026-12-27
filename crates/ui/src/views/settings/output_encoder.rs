//! The video encoder section of the Output page (`TASK.md` 7.3,
//! ADR-0245): the rate control, the bitrate and peak or the quality, the
//! keyframe interval, B-frames, the preset and a low-latency switch.
//!
//! The section offers only what the encoder in use takes
//! ([`OutputEncoder`], from the composition root): the rate controls it
//! offers, B-frames only where it reorders pictures, and each preset with
//! the native parameters it maps to. The fields are checked as they are
//! typed, each problem under its own field. The settings come from the
//! preferences port and are saved through it with Save or Enter, on the
//! background executor, one save at a time. The section speaks the
//! interface's language (ADR-0118).

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    div, prelude::*, AnyElement, App, Context, Div, Entity, FontWeight, Role, SharedString,
    Stateful, Subscription, Toggled, WeakEntity,
};
use openrecord_application::ports::encoding::{QualityPreset, RateControlModeKind};
use openrecord_application::ports::preferences::PreferencesStore;
use openrecord_application::services::encoder_settings::output::{
    FieldIssue, FieldProblem, OutputEncoder, OutputField, OutputForm, OutputVideoSettings, PRESETS,
};

use super::page::{column, error_note, note};
use super::status_pages::render_status_page;
use super::{SettingsCategory, SettingsView};
use crate::components::{
    button, field, glass_panel, section_header, segmented, toggle, ButtonKind, FieldMessage,
    FieldState, OnChange, TextInput, TextInputEvent, SWITCH_RADIUS,
};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};

/// Room in a field: more than any valid value, so that a long paste is
/// reported rather than cut to a number that passes.
const FIELD_BYTES: usize = 16;

/// The focus names of the section's controls.
const RATE_FOCUS: &str = "output-encoder-rate";
const PRESET_FOCUS: &str = "output-encoder-preset";
const LATENCY_FOCUS: &str = "output-encoder-latency";
const SAVE: &str = "output-encoder-save";
const DEFAULTS: &str = "output-encoder-default";

/// The text fields, in the order they are shown.
const TEXT_FIELDS: [OutputField; 5] = [
    OutputField::Bitrate,
    OutputField::Peak,
    OutputField::Quality,
    OutputField::KeyframeInterval,
    OutputField::BFrames,
];

/// The label of `kind` on the rate control choice.
pub(super) const fn rate_label(kind: RateControlModeKind) -> Key {
    match kind {
        RateControlModeKind::Cbr => Key::OutputEncoderRateCbr,
        RateControlModeKind::Vbr => Key::OutputEncoderRateVbr,
        RateControlModeKind::Cq => Key::OutputEncoderRateCq,
        RateControlModeKind::Cqp => Key::OutputEncoderRateCqp,
    }
}

/// The label of `preset` on the preset choice.
pub(super) const fn preset_label(preset: QualityPreset) -> Key {
    match preset {
        QualityPreset::UltraFast => Key::OutputEncoderPresetFastest,
        QualityPreset::Fast => Key::OutputEncoderPresetFast,
        QualityPreset::Balanced => Key::OutputEncoderPresetBalanced,
        QualityPreset::HighQuality => Key::OutputEncoderPresetQuality,
        QualityPreset::Placebo => Key::OutputEncoderPresetBest,
    }
}

/// The label of a text field.
const fn field_label(field: OutputField) -> Key {
    match field {
        OutputField::Bitrate => Key::OutputEncoderBitrate,
        OutputField::Peak => Key::OutputEncoderPeak,
        OutputField::Quality => Key::OutputEncoderQuality,
        OutputField::KeyframeInterval => Key::OutputEncoderKeyframe,
        OutputField::BFrames | OutputField::RateControl => Key::OutputEncoderBFrames,
    }
}

/// What is wrong with a field, in `language`.
pub(super) fn issue_text(issue: FieldIssue, language: Language) -> String {
    match issue {
        FieldIssue::Empty => text(Key::OutputEncoderEmpty, language).to_owned(),
        FieldIssue::NotANumber => text(Key::OutputEncoderNotANumber, language).to_owned(),
        FieldIssue::OutOfRange { min, max } => fill(
            Key::OutputEncoderRange,
            language,
            &[("min", &min.to_string()), ("max", &max.to_string())],
        ),
        FieldIssue::NotOffered => text(Key::OutputEncoderNotOffered, language).to_owned(),
        FieldIssue::PeakBelowAverage => text(Key::OutputEncoderPeakBelow, language).to_owned(),
    }
}

/// The text fields shown for `kind` on an encoder that reorders up to
/// `b_frames` pictures: the bitrate of a constant bitrate, the bitrate
/// and peak of a variable one, the quality otherwise, then the keyframe
/// interval, and B-frames where the encoder makes them.
pub(super) fn shown_fields(kind: RateControlModeKind, b_frames: u8) -> Vec<OutputField> {
    TEXT_FIELDS
        .into_iter()
        .filter(|field| match field {
            OutputField::Bitrate => {
                matches!(kind, RateControlModeKind::Cbr | RateControlModeKind::Vbr)
            }
            OutputField::Peak => kind == RateControlModeKind::Vbr,
            OutputField::Quality => {
                matches!(kind, RateControlModeKind::Cq | RateControlModeKind::Cqp)
            }
            OutputField::BFrames => b_frames > 0,
            OutputField::KeyframeInterval | OutputField::RateControl => true,
        })
        .collect()
}

/// The message under `field`: its first problem, or `help`.
pub(super) fn field_message(
    problems: &[FieldProblem],
    field: OutputField,
    help: String,
    language: Language,
) -> FieldMessage {
    problems
        .iter()
        .find(|problem| problem.field == field)
        .map_or(FieldMessage::Help(help.into()), |problem| {
            FieldMessage::Error(issue_text(problem.issue, language).into())
        })
}

/// A line under the section: what happened, said in the language of the
/// moment it is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum EncoderNotice {
    /// The settings were saved.
    Saved,
    /// The settings were not saved, for a reason the port gave.
    NotSaved(String),
}

impl EncoderNotice {
    /// What the line says in `language`.
    pub(super) fn text(&self, language: Language) -> String {
        match self {
            Self::Saved => text(Key::OutputEncoderSaved, language).to_owned(),
            Self::NotSaved(reason) => fill(
                Key::OutputEncoderNotSaved,
                language,
                &[("reason", reason.as_str())],
            ),
        }
    }
}

/// The five text fields and their subscriptions, which live and die with
/// them.
#[derive(Debug)]
struct EncoderFields {
    /// Bitrate, peak, quality, keyframe interval, B-frames, in the order
    /// of [`TEXT_FIELDS`].
    inputs: [Entity<TextInput>; 5],
    /// The language their accessible names are in.
    language: Language,
    _events: Vec<Subscription>,
}

/// How often the page asks for an encoder that is not known yet, and how
/// many times: a minute in all.
const ENCODER_POLL: Duration = Duration::from_millis(250);
const ENCODER_POLLS: u32 = 240;

/// The section's state.
#[derive(Debug, Default)]
pub(super) struct EncoderSection {
    /// The settings in use, as last read or saved; `None` until the first
    /// answer.
    saved: Option<OutputVideoSettings>,
    /// The choices not typed (rate control, preset, low latency) as the
    /// user set them; `None` until the first answer.
    picked: Option<OutputVideoSettings>,
    /// A read is in flight.
    reading: bool,
    /// A save is in flight.
    saving: bool,
    /// The encoder was not known when the page was drawn, and it is asked
    /// for again.
    awaited: bool,
    /// The fields, made once the settings are read.
    fields: Option<EncoderFields>,
    /// The line under the section.
    notice: Option<EncoderNotice>,
}

impl EncoderSection {
    /// Whether nothing was read and nothing asked yet.
    fn needs_read(&self) -> bool {
        self.saved.is_none() && !self.reading
    }

    /// The form of the choices picked and `typed`, the texts of the
    /// fields in the order of [`TEXT_FIELDS`].
    pub(super) fn form(&self, typed: &[String; 5]) -> Option<OutputForm> {
        let picked = self.picked?;
        Some(OutputForm {
            rate_control: picked.rate_control,
            preset: picked.preset,
            low_latency: picked.low_latency,
            bitrate: typed[0].clone(),
            peak: typed[1].clone(),
            quality: typed[2].clone(),
            keyframe_seconds: typed[3].clone(),
            b_frames: typed[4].clone(),
        })
    }

    /// A save of `settings` returned `result`; whether it was kept.
    pub(super) fn finish_save(
        &mut self,
        settings: OutputVideoSettings,
        result: Result<(), String>,
    ) -> bool {
        self.saving = false;
        match result {
            Ok(()) => {
                self.saved = Some(settings);
                self.notice = Some(EncoderNotice::Saved);
                true
            }
            Err(reason) => {
                self.notice = Some(EncoderNotice::NotSaved(reason));
                false
            }
        }
    }
}

impl SettingsView {
    /// Read the saved settings on the background executor. Settings that
    /// cannot be read show the encoder's stream default.
    fn read_encoder_settings(&mut self, encoder: &OutputEncoder, cx: &mut Context<'_, Self>) {
        let Some(preferences) = preferences(cx) else {
            return;
        };
        self.encoder.reading = true;
        let encoder = encoder.clone();
        cx.spawn(async move |this, cx| {
            let saved = cx
                .background_executor()
                .spawn(async move { preferences.output_video() })
                .await
                .ok()
                .flatten();
            let settings = encoder.settings_or_default(saved);
            this.update(cx, |view, cx| {
                view.encoder.reading = false;
                view.encoder.saved = Some(settings);
                view.encoder.picked = Some(settings);
                view.make_encoder_fields(&settings, cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// New fields holding `settings`.
    fn make_encoder_fields(&mut self, settings: &OutputVideoSettings, cx: &mut Context<'_, Self>) {
        let language = locale::language(cx);
        let form = OutputForm::from_settings(settings);
        let values = [
            form.bitrate,
            form.peak,
            form.quality,
            form.keyframe_seconds,
            form.b_frames,
        ];
        let inputs = std::array::from_fn(|index| {
            let label = text(field_label(TEXT_FIELDS[index]), language);
            let value = values[index].clone();
            cx.new(|cx| TextInput::plain("", label, FIELD_BYTES, cx).with_text(&value))
        });
        let events = inputs
            .iter()
            .map(|input| {
                cx.subscribe(input, |view, _, event: &TextInputEvent, cx| match event {
                    TextInputEvent::Submitted => view.save_encoder_settings(None, cx),
                    TextInputEvent::Changed => {
                        view.encoder.notice = None;
                        view.mark_encoder_fields(cx);
                        cx.notify();
                    }
                    TextInputEvent::Cancelled => {}
                })
            })
            .collect();
        self.encoder.fields = Some(EncoderFields {
            inputs,
            language,
            _events: events,
        });
    }

    /// The texts of the fields, in the order of [`TEXT_FIELDS`].
    fn typed_encoder(&self, cx: &App) -> Option<[String; 5]> {
        let fields = self.encoder.fields.as_ref()?;
        Some(std::array::from_fn(|index| {
            fields.inputs[index].read(cx).text().to_owned()
        }))
    }

    /// The settings the section holds now, or every field problem.
    fn checked_encoder(
        &self,
        encoder: &OutputEncoder,
        cx: &App,
    ) -> Option<Result<OutputVideoSettings, Vec<FieldProblem>>> {
        let typed = self.typed_encoder(cx)?;
        let form = self.encoder.form(&typed)?;
        let saved = self.encoder.saved?;
        Some(encoder.check(&form, &saved))
    }

    /// Show which fields hold a problem.
    fn mark_encoder_fields(&mut self, cx: &mut Context<'_, Self>) {
        let Some(encoder) = output_encoder(cx) else {
            return;
        };
        let problems = match self.checked_encoder(&encoder, cx) {
            Some(Err(problems)) => problems,
            _ => Vec::new(),
        };
        let Some(fields) = self.encoder.fields.as_ref() else {
            return;
        };
        for (input, field) in fields.inputs.iter().zip(TEXT_FIELDS) {
            let state = if problems.iter().any(|problem| problem.field == field) {
                FieldState::Invalid
            } else {
                FieldState::Normal
            };
            input.update(cx, |input, cx| input.set_state(state, cx));
        }
    }

    /// Change the choices not typed, then check the fields again.
    fn pick_encoder(
        &mut self,
        change: impl FnOnce(&mut OutputVideoSettings),
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(picked) = self.encoder.picked.as_mut() {
            change(picked);
            self.encoder.notice = None;
            self.mark_encoder_fields(cx);
            cx.notify();
        }
    }

    /// Save `chosen`, or what the section holds when `None`.
    fn save_encoder_settings(
        &mut self,
        chosen: Option<OutputVideoSettings>,
        cx: &mut Context<'_, Self>,
    ) {
        if self.encoder.saving {
            return;
        }
        let (Some(preferences), Some(encoder)) = (preferences(cx), output_encoder(cx)) else {
            return;
        };
        let settings = if let Some(settings) = chosen {
            settings
        } else {
            // The fields already show why settings are refused.
            let Some(Ok(settings)) = self.checked_encoder(&encoder, cx) else {
                return;
            };
            if Some(settings) == self.encoder.saved {
                return;
            }
            settings
        };
        self.encoder.saving = true;
        self.encoder.notice = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { preferences.save_output_video(settings) })
                .await
                .map_err(|error| error.to_string());
            this.update(cx, |view, cx| {
                if view.encoder.finish_save(settings, result) && chosen.is_some() {
                    // Use defaults replaces what is picked and typed.
                    view.encoder.picked = Some(settings);
                    view.make_encoder_fields(&settings, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Draw the page again once its encoder is known: a graphics card
    /// chosen just before takes seconds to prepare (ADR-0345), and nothing
    /// else redraws the page then. A build that names none stops asking.
    fn await_encoder(&mut self, cx: &mut Context<'_, Self>) {
        if std::mem::replace(&mut self.encoder.awaited, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            for _ in 0..ENCODER_POLLS {
                cx.background_executor().timer(ENCODER_POLL).await;
                let asked_again = this.update(cx, |view, cx| {
                    let waits = view.encoder.awaited && output_encoder(cx).is_none();
                    if !waits {
                        cx.notify();
                    }
                    waits
                });
                if !asked_again.unwrap_or(false) {
                    return;
                }
            }
        })
        .detach();
    }

    /// The Output page: what the ports report, then the video encoder
    /// section.
    pub(super) fn render_output(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let facts = render_status_page(SettingsCategory::Output, palette, cx)
            .unwrap_or_else(|| div().into_any_element());
        column()
            .child(facts)
            .child(self.encoder_section(palette, cx))
            .into_any_element()
    }

    /// The video encoder section of the Output page.
    pub(super) fn encoder_section(&mut self, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let language = locale::language(cx);
        let panel = glass_panel(palette).child(section_header(
            text(Key::OutputEncoderSection, language),
            None,
            palette,
        ));
        let Some(encoder) = output_encoder(cx) else {
            self.await_encoder(cx);
            return panel.child(note(text(Key::OutputEncoderUnknown, language), palette));
        };
        self.encoder.awaited = false;
        if self.encoder.needs_read() {
            self.read_encoder_settings(&encoder, cx);
        }
        let (Some(picked), Some(fields)) = (self.encoder.picked, self.encoder.fields.as_mut())
        else {
            return panel.child(note(text(Key::OutputEncoderReading, language), palette));
        };
        let inputs = fields.inputs.clone();
        if fields.language != language {
            // The language changed since the fields were made: rename them.
            fields.language = language;
            for (input, field) in inputs.iter().zip(TEXT_FIELDS) {
                input.update(cx, |input, cx| {
                    input.set_labels("", text(field_label(field), language), cx);
                });
            }
        }
        let checked = self.checked_encoder(&encoder, cx);
        let problems: &[FieldProblem] = match &checked {
            Some(Err(problems)) => problems,
            _ => &[],
        };
        let controls = &encoder.controls;
        let view = cx.entity().downgrade();
        let mut column = panel.child(note(
            fill(
                Key::OutputEncoderBackend,
                language,
                &[("name", controls.descriptor.display_name.as_str())],
            ),
            palette,
        ));
        column = column
            .child(self.rate_choice(&encoder, picked, problems, &view, language, palette, cx));
        for shown in text_fields(&encoder, picked, &inputs, problems, language, palette) {
            column = column.child(shown);
        }
        if controls.b_frames() == 0 {
            column = column.child(note(text(Key::OutputEncoderNoBFrames, language), palette));
        }
        column = column
            .child(self.preset_choice(&encoder, picked, &view, language, palette, cx))
            .child(self.latency_switch(picked.low_latency, language, palette, cx));
        let buttons = self.encoder_buttons(&encoder, checked.as_ref(), language, palette, cx);
        let notice = self.encoder.notice.as_ref().map(|notice| {
            let said = notice.text(language);
            match notice {
                EncoderNotice::Saved => note(said, palette).into_any_element(),
                EncoderNotice::NotSaved(_) => {
                    error_note("output-encoder-problem", said, palette).into_any_element()
                }
            }
        });
        column.child(buttons).children(notice)
    }

    /// Save and Use defaults, each enabled when it would change something.
    fn encoder_buttons(
        &mut self,
        encoder: &OutputEncoder,
        checked: Option<&Result<OutputVideoSettings, Vec<FieldProblem>>>,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let controls = &encoder.controls;
        let idle = !self.encoder.saving;
        let can_save =
            idle && matches!(checked, Some(Ok(settings)) if Some(*settings) != self.encoder.saved);
        let default = OutputVideoSettings::stream_default(controls);
        let can_reset = idle && self.encoder.saved != Some(default);
        let save =
            self.encoder_button(SAVE, text(Key::CommonSave, language), can_save, palette, cx);
        let save = if can_save {
            save.on_click(cx.listener(|view, _, _, cx| view.save_encoder_settings(None, cx)))
        } else {
            save
        };
        let reset = self.encoder_button(
            DEFAULTS,
            text(Key::SpaceUseDefaults, language),
            can_reset,
            palette,
            cx,
        );
        let reset = if can_reset {
            reset.on_click(cx.listener(move |view, _, _, cx| {
                view.save_encoder_settings(Some(default), cx);
            }))
        } else {
            reset
        };
        div()
            .flex()
            .flex_wrap()
            .justify_end()
            .gap(px(spacing::S))
            .child(reset)
            .child(save)
    }

    /// The rate controls the encoder offers.
    #[allow(clippy::too_many_arguments)]
    fn rate_choice(
        &mut self,
        encoder: &OutputEncoder,
        picked: OutputVideoSettings,
        problems: &[FieldProblem],
        view: &WeakEntity<Self>,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let kinds = encoder.controls.rate_controls();
        let labels: Vec<SharedString> = kinds
            .iter()
            .map(|kind| SharedString::new_static(text(rate_label(*kind), language)))
            .collect();
        let selected = kinds
            .iter()
            .position(|kind| *kind == picked.rate_control)
            .unwrap_or_default();
        let on_select = picker(view, move |index, settings| {
            if let Some(kind) = kinds.get(index) {
                settings.rate_control = *kind;
            }
        });
        let focus = self.focus.get(RATE_FOCUS, 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let title = text(Key::OutputEncoderRate, language);
        let choices = segmented(
            "output-encoder-rate",
            &labels,
            selected,
            &focus,
            ringed,
            palette,
            &on_select,
        )
        .aria_label(title);
        let help = match field_message(
            problems,
            OutputField::RateControl,
            text(Key::OutputEncoderRateHelp, language).to_owned(),
            language,
        ) {
            FieldMessage::Error(said) => {
                error_note("output-encoder-rate-problem", said, palette).into_any_element()
            }
            FieldMessage::Help(said) => note(said, palette).into_any_element(),
            FieldMessage::None => div().into_any_element(),
        };
        labelled(title, choices).child(help)
    }

    /// The presets, with the native parameters of the one picked.
    fn preset_choice(
        &mut self,
        encoder: &OutputEncoder,
        picked: OutputVideoSettings,
        view: &WeakEntity<Self>,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let labels: Vec<SharedString> = PRESETS
            .iter()
            .map(|preset| SharedString::new_static(text(preset_label(*preset), language)))
            .collect();
        let selected = PRESETS
            .iter()
            .position(|preset| *preset == picked.preset)
            .unwrap_or_default();
        let on_select = picker(view, |index, settings| {
            if let Some(preset) = PRESETS.get(index) {
                settings.preset = *preset;
            }
        });
        let focus = self.focus.get(PRESET_FOCUS, 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let title = text(Key::OutputEncoderPreset, language);
        let choices = segmented(
            "output-encoder-preset",
            &labels,
            selected,
            &focus,
            ringed,
            palette,
            &on_select,
        )
        .aria_label(title);
        let parameters = encoder.controls.preset_parameters(picked.preset);
        labelled(title, choices).child(note(
            fill(
                Key::OutputEncoderPresetHelp,
                language,
                &[("parameters", parameters)],
            ),
            palette,
        ))
    }

    /// The low-latency switch.
    fn latency_switch(
        &mut self,
        on: bool,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let focus = self.focus.get(LATENCY_FOCUS, 0, cx);
        let switch = self
            .focusable(
                toggle("output-encoder-latency", on, palette)
                    .role(Role::Switch)
                    .aria_label(text(Key::OutputEncoderLowLatency, language))
                    .aria_toggled(if on { Toggled::True } else { Toggled::False }),
                &focus,
                SWITCH_RADIUS,
                palette,
            )
            .on_click(cx.listener(move |view, _, _, cx| {
                view.pick_encoder(|settings| settings.low_latency = !on, cx);
            }));
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(spacing::L))
            .py(px(spacing::XS))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(text(Key::OutputEncoderLowLatency, language)),
                    )
                    .child(
                        div()
                            .text_size(px(font_size::CAPTION))
                            .text_color(palette.text_faint)
                            .child(text(Key::OutputEncoderLowLatencyHelp, language)),
                    ),
            )
            .child(switch)
    }

    fn encoder_button(
        &mut self,
        id: &'static str,
        label: &'static str,
        enabled: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let element = button(id, label, ButtonKind::Secondary, !enabled, palette);
        if !enabled {
            return element;
        }
        let focus = self.focus.get(id, 0, cx);
        self.focusable(element, &focus, radius::MD, palette)
    }
}

/// The text fields shown for `picked` on `encoder`, each with its help or
/// its first problem.
fn text_fields(
    encoder: &OutputEncoder,
    picked: OutputVideoSettings,
    inputs: &[Entity<TextInput>; 5],
    problems: &[FieldProblem],
    language: Language,
    palette: &Palette,
) -> Vec<Div> {
    let controls = &encoder.controls;
    let mut shown = Vec::new();
    for field_kind in shown_fields(picked.rate_control, controls.b_frames()) {
        let index = TEXT_FIELDS
            .iter()
            .position(|each| *each == field_kind)
            .unwrap_or_default();
        let help = match field_kind {
            OutputField::Bitrate => text(Key::OutputEncoderBitrateHelp, language).to_owned(),
            OutputField::Peak if !controls.limits.holds_peak_bitrate => {
                text(Key::OutputEncoderPeakNotHeld, language).to_owned()
            }
            OutputField::Peak => text(Key::OutputEncoderPeakHelp, language).to_owned(),
            OutputField::Quality => text(Key::OutputEncoderQualityHelp, language).to_owned(),
            OutputField::KeyframeInterval => {
                text(Key::OutputEncoderKeyframeHelp, language).to_owned()
            }
            OutputField::BFrames | OutputField::RateControl => fill(
                Key::OutputEncoderBFramesHelp,
                language,
                &[("max", &controls.b_frames().to_string())],
            ),
        };
        shown.push(field(
            text(field_label(field_kind), language),
            inputs[index].clone(),
            field_message(problems, field_kind, help, language),
            palette,
        ));
    }
    shown
}

/// A segmented control's handler: changes the picked settings as `pick`
/// does for the option picked.
fn picker(
    view: &WeakEntity<SettingsView>,
    pick: impl Fn(usize, &mut OutputVideoSettings) + 'static,
) -> OnChange<usize> {
    let view = view.clone();
    let pick = Rc::new(pick);
    Rc::new(move |index: usize, _, cx| {
        let pick = Rc::clone(&pick);
        // The view only goes away with its window.
        let _ = view.update(cx, |view, cx| {
            view.pick_encoder(|settings| pick(index, settings), cx);
        });
    })
}

/// `control` under its title.
fn labelled(title: &'static str, control: Stateful<Div>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(spacing::XS))
        .child(div().font_weight(FontWeight::MEDIUM).child(title))
        .child(control)
}

/// The preferences port, if the services are wired.
fn preferences(cx: &App) -> Option<Arc<dyn PreferencesStore>> {
    cx.try_global::<UiServices>()
        .map(|services| Arc::clone(&services.preferences))
}

/// The encoder the section sets, if the composition root named one.
fn output_encoder(cx: &App) -> Option<OutputEncoder> {
    cx.try_global::<UiServices>()
        .and_then(|services| services.output_encoder.output_encoder())
}

#[cfg(test)]
mod tests {
    use openrecord_application::ports::encoding::{
        BackendDescriptor, BackendId, BackendKind, VideoCodec,
    };
    use openrecord_application::services::encoder_settings::output::EncoderControls;
    use openrecord_application::services::encoder_settings::EncoderLimits;
    use openrecord_domain::canvas::FrameRate;

    use super::*;

    fn test_encoder(b_frames: bool) -> OutputEncoder {
        OutputEncoder {
            controls: EncoderControls {
                descriptor: BackendDescriptor {
                    id: BackendId::new("software.test"),
                    display_name: "Test encoder".into(),
                    kind: BackendKind::Software,
                    supported_video_codecs: vec![VideoCodec::Av1],
                    supported_audio_codecs: vec![],
                    supported_pixel_formats: vec![],
                    rate_control_modes: vec![RateControlModeKind::Vbr, RateControlModeKind::Cq],
                    max_width: 7680,
                    max_height: 4320,
                    max_fps_num: 240,
                    max_fps_den: 1,
                    supports_b_frames: b_frames,
                    supports_hdr: false,
                },
                limits: EncoderLimits {
                    max_bitrate_kbps: 50_000,
                    ..EncoderLimits::NONE
                },
                max_b_frames: 3,
                presets: PRESETS.map(|preset| (preset, format!("{preset:?}"))),
            },
            frame_rate: FrameRate::FPS_30,
        }
    }

    #[test]
    fn each_rate_control_shows_its_own_fields() {
        use OutputField::{BFrames, Bitrate, KeyframeInterval, Peak, Quality};
        assert_eq!(
            shown_fields(RateControlModeKind::Cbr, 0),
            vec![Bitrate, KeyframeInterval]
        );
        assert_eq!(
            shown_fields(RateControlModeKind::Vbr, 2),
            vec![Bitrate, Peak, KeyframeInterval, BFrames]
        );
        for kind in [RateControlModeKind::Cq, RateControlModeKind::Cqp] {
            assert_eq!(
                shown_fields(kind, 4),
                vec![Quality, KeyframeInterval, BFrames]
            );
        }
    }

    #[test]
    fn a_problem_is_said_under_its_field_and_help_elsewhere() {
        let problems = [FieldProblem {
            field: OutputField::Peak,
            issue: FieldIssue::OutOfRange { min: 1, max: 50 },
        }];
        assert_eq!(
            field_message(
                &problems,
                OutputField::Peak,
                "help".into(),
                Language::English
            ),
            FieldMessage::Error("Type a number from 1 to 50.".into())
        );
        assert_eq!(
            field_message(
                &problems,
                OutputField::Peak,
                "aide".into(),
                Language::French
            ),
            FieldMessage::Error("Saisissez un nombre de 1 à 50.".into())
        );
        assert_eq!(
            field_message(
                &problems,
                OutputField::Bitrate,
                "help".into(),
                Language::English
            ),
            FieldMessage::Help("help".into())
        );
    }

    #[test]
    fn every_issue_reads_as_a_sentence_in_every_language() {
        for language in Language::ALL {
            for issue in [
                FieldIssue::Empty,
                FieldIssue::NotANumber,
                FieldIssue::OutOfRange { min: 0, max: 51 },
                FieldIssue::NotOffered,
                FieldIssue::PeakBelowAverage,
            ] {
                let line = issue_text(issue, language);
                assert!(line.starts_with(char::is_uppercase), "{line}");
                assert!(line.ends_with('.'), "{line}");
                assert!(!line.contains('{'), "{line}");
            }
        }
    }

    #[test]
    fn the_form_holds_the_picks_and_the_typed_texts() {
        let encoder = test_encoder(true);
        let saved = encoder.settings_or_default(None);
        assert_eq!(saved.rate_control, RateControlModeKind::Vbr);
        let mut section = EncoderSection {
            saved: Some(saved),
            picked: Some(saved),
            ..EncoderSection::default()
        };
        let typed = ["4000", "3000", "23", "2", "2"].map(String::from);
        let form = section.form(&typed).unwrap();
        assert_eq!(
            encoder.check(&form, &saved),
            Err(vec![FieldProblem {
                field: OutputField::Peak,
                issue: FieldIssue::PeakBelowAverage,
            }])
        );
        section.picked = Some(OutputVideoSettings {
            rate_control: RateControlModeKind::Cq,
            low_latency: false,
            ..saved
        });
        let picked = encoder
            .check(&section.form(&typed).unwrap(), &saved)
            .expect("constant quality ignores the bitrate fields");
        assert_eq!(picked.rate_control, RateControlModeKind::Cq);
        assert_eq!(picked.quality, 23);
        assert_eq!(picked.b_frames, 2);
        assert!(!picked.low_latency);
        // Without B-frames on the encoder, 2 is refused under its field.
        assert_eq!(
            test_encoder(false).check(&section.form(&typed).unwrap(), &saved),
            Err(vec![FieldProblem {
                field: OutputField::BFrames,
                issue: FieldIssue::OutOfRange { min: 0, max: 0 },
            }])
        );
    }

    #[test]
    fn a_save_says_it_was_kept_or_why_not() {
        let saved = test_encoder(false).settings_or_default(None);
        let mut section = EncoderSection {
            saving: true,
            ..EncoderSection::default()
        };
        assert!(section.finish_save(saved, Ok(())));
        assert!(!section.saving);
        assert_eq!(section.saved, Some(saved));
        assert_eq!(
            section.notice.as_ref().map(|n| n.text(Language::English)),
            Some("The encoder settings were saved.".into())
        );
        section.saving = true;
        let other = OutputVideoSettings {
            quality: 10,
            ..saved
        };
        assert!(!section.finish_save(other, Err("the disk is full".into())));
        assert_eq!(section.saved, Some(saved));
        assert_eq!(
            section.notice.as_ref().map(|n| n.text(Language::French)),
            Some(
                "Impossible d’enregistrer les réglages de l’encodeur\u{a0}: le disque est plein."
                    .into()
            )
        );
    }

    #[test]
    fn every_choice_has_a_label_in_every_language() {
        for language in Language::ALL {
            for kind in [
                RateControlModeKind::Cbr,
                RateControlModeKind::Vbr,
                RateControlModeKind::Cq,
                RateControlModeKind::Cqp,
            ] {
                assert_ne!(text(rate_label(kind), language), "");
            }
            let presets: Vec<&str> = PRESETS
                .iter()
                .map(|preset| text(preset_label(*preset), language))
                .collect();
            let mut distinct = presets.clone();
            distinct.sort_unstable();
            distinct.dedup();
            assert_eq!(distinct.len(), PRESETS.len(), "{presets:?}");
        }
    }

    #[test]
    fn the_section_reads_once_until_answered() {
        let mut section = EncoderSection::default();
        assert!(section.needs_read());
        section.reading = true;
        assert!(!section.needs_read());
        section.reading = false;
        section.saved = Some(test_encoder(false).settings_or_default(None));
        assert!(!section.needs_read());
    }

    /// The section asks the services' source at each use, so an encoder
    /// the composition root learns once its probe ends shows without a
    /// restart (ADR-0263).
    #[test]
    fn the_section_names_the_encoder_once_its_source_knows_it() {
        use std::sync::Mutex;

        use gpui::TestAppContext;
        use openrecord_application::services::encoder_settings::output_plan::OutputEncoderSource;

        struct Later(Mutex<Option<OutputEncoder>>);

        impl OutputEncoderSource for Later {
            fn output_encoder(&self) -> Option<OutputEncoder> {
                self.0.lock().unwrap().clone()
            }
        }

        let later = Arc::new(Later(Mutex::new(None)));
        let mut services = UiServices::in_memory();
        services.output_encoder = Arc::clone(&later) as _;
        let mut app = TestAppContext::single();
        app.set_global(services);
        app.read(|cx| assert!(output_encoder(cx).is_none(), "not probed yet"));
        *later.0.lock().unwrap() = Some(test_encoder(false));
        app.read(|cx| {
            let named = output_encoder(cx).expect("named once known");
            assert_eq!(named.controls.descriptor.display_name, "Test encoder");
        });
    }

    /// A card chosen on the Advanced page is prepared for some seconds: an
    /// Output page opened meanwhile shows the encoder without a click.
    #[test]
    fn a_page_opened_before_the_encoder_is_known_shows_it_by_itself() {
        use std::sync::Mutex;

        use gpui::{px, size, TestAppContext, VisualTestContext, WeakEntity};
        use openrecord_application::services::encoder_settings::output_plan::OutputEncoderSource;

        use crate::theme::{Appearance, ThemeSettings};

        struct Later(Mutex<Option<OutputEncoder>>);

        impl OutputEncoderSource for Later {
            fn output_encoder(&self) -> Option<OutputEncoder> {
                self.0.lock().unwrap().clone()
            }
        }

        let later = Arc::new(Later(Mutex::new(None)));
        let mut services = UiServices::in_memory();
        services.output_encoder = Arc::clone(&later) as _;
        let mut app = TestAppContext::single();
        app.set_global(services);
        app.set_global(Appearance {
            settings: ThemeSettings::default(),
        });
        let window = app.open_window(size(px(1200.0), px(900.0)), |_, cx| {
            SettingsView::new(WeakEntity::new_invalid(), cx)
        });
        let view = window.root(&mut app).expect("the view");
        let mut cx = VisualTestContext::from_window(window.into(), &app);
        view.update(&mut cx, |view, cx| view.select(SettingsCategory::Output, cx));
        cx.run_until_parked();
        cx.executor().advance_clock(ENCODER_POLL * 3);
        cx.run_until_parked();
        view.read_with(&cx, |view, _| assert!(view.encoder.fields.is_none()));

        *later.0.lock().unwrap() = Some(test_encoder(false));
        cx.executor().advance_clock(ENCODER_POLL);
        cx.run_until_parked();
        view.read_with(&cx, |view, _| assert!(view.encoder.fields.is_some()));
    }
}
