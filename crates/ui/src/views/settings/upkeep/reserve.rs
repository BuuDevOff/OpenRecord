//! The size of the emergency reserve on the Recovery page (ADR-0084,
//! ADR-0344), in MiB, with Save and Use default. The next recording and
//! the next replay save read it; the running recording keeps the reserve
//! it holds.

use std::ops::RangeInclusive;
use std::sync::Arc;

use gpui::{div, prelude::*, Context, Div};
use openrecord_application::ports::preferences::{
    default_reserve_mib, PreferencesStore, MAX_RESERVE_MIB, MIN_RESERVE_MIB,
};

use super::super::page::{error_note, note, section_title, settings_panel};
use super::super::SettingsView;
use super::NumberField;
use crate::components::{ButtonKind, TextInputEvent};
use crate::locale::{self, fill, text, Key};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, spacing};

/// The sizes offered.
pub(super) const SIZES: RangeInclusive<u32> = MIN_RESERVE_MIB..=MAX_RESERVE_MIB;

/// The section's state.
#[derive(Debug, Default)]
pub(super) struct ReserveSection {
    /// The field, made when the section is first drawn.
    pub(super) field: Option<NumberField>,
    /// A save is in flight.
    saving: bool,
    /// How the last save ended.
    pub(super) saved: Option<Result<(), String>>,
}

impl SettingsView {
    /// The section.
    pub(in super::super) fn reserve_section(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let language = locale::language(cx);
        let kept = kept_size(cx);
        let mut field = self
            .upkeep
            .reserve
            .field
            .take()
            .unwrap_or_else(|| size_field(kept, cx));
        let typed = field.number(cx);
        let drawn = field.draw(Key::ReserveHelp, palette, cx);
        self.upkeep.reserve.field = Some(field);
        let idle = !self.upkeep.reserve.saving;
        let can_save = idle && typed.is_ok_and(|typed| typed != kept);
        let default = default_reserve_mib();
        let can_reset = idle && (typed != Ok(default) || kept != default);
        let save = self
            .upkeep_button(
                "reserve-save",
                Key::CommonSave,
                ButtonKind::Secondary,
                can_save,
                palette,
                cx,
            )
            .when(can_save, |save| {
                save.on_click(cx.listener(|view, _, _, cx| view.save_reserve(None, cx)))
            });
        let reset = self
            .upkeep_button(
                "reserve-default",
                Key::CommonUseDefault,
                ButtonKind::Secondary,
                can_reset,
                palette,
                cx,
            )
            .when(can_reset, |reset| {
                reset.on_click(
                    cx.listener(move |view, _, _, cx| view.save_reserve(Some(default), cx)),
                )
            });
        let said = self.upkeep.reserve.saved.as_ref().map(|saved| match saved {
            Ok(()) => note(text(Key::ReserveSaved, language), palette).into_any_element(),
            Err(reason) => error_note(
                "reserve-problem",
                fill(Key::ReserveNotSaved, language, &[("reason", reason)]),
                palette,
            )
            .into_any_element(),
        });
        settings_panel(palette)
            .child(section_title(
                text(Key::ReserveSection, language),
                None,
                palette,
            ))
            .child(drawn)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap(px(spacing::S))
                    .child(reset)
                    .child(save),
            )
            .children(said)
    }

    /// Save `chosen`, or the size typed, on the background executor. A
    /// size that cannot be used is not saved: the field says why.
    pub(super) fn save_reserve(&mut self, chosen: Option<u32>, cx: &mut Context<'_, Self>) {
        let typed = self
            .upkeep
            .reserve
            .field
            .as_ref()
            .and_then(|field| field.number(cx).ok());
        let Some(size) = chosen.or(typed) else {
            return;
        };
        let Some(preferences) = preferences(cx).filter(|_| !self.upkeep.reserve.saving) else {
            return;
        };
        self.upkeep.reserve.saving = true;
        self.upkeep.reserve.saved = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            // The default is kept as no choice, as the disk space levels.
            let stored = (size != default_reserve_mib()).then_some(size);
            let result = cx
                .background_executor()
                .spawn(async move { preferences.save_emergency_reserve_mib(stored) })
                .await
                .map_err(|error| error.to_string());
            this.update(cx, |view, cx| {
                view.upkeep.reserve.saving = false;
                // Use default replaces what is typed.
                if chosen.is_some() && result.is_ok() {
                    view.upkeep.reserve.field = Some(size_field(size, cx));
                }
                view.upkeep.reserve.saved = Some(result);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

fn size_field(size: u32, cx: &mut Context<'_, SettingsView>) -> NumberField {
    NumberField::new(size, Key::ReserveLabel, SIZES, edited, cx)
}

fn edited(view: &mut SettingsView, event: TextInputEvent, cx: &mut Context<'_, SettingsView>) {
    match event {
        TextInputEvent::Submitted => view.save_reserve(None, cx),
        TextInputEvent::Changed => view.upkeep.reserve.saved = None,
        TextInputEvent::Cancelled => {}
    }
}

fn preferences(cx: &Context<'_, SettingsView>) -> Option<Arc<dyn PreferencesStore>> {
    cx.try_global::<UiServices>()
        .map(|services| Arc::clone(&services.preferences))
}

/// The size the next recording holds.
fn kept_size(cx: &Context<'_, SettingsView>) -> u32 {
    preferences(cx)
        .and_then(|preferences| preferences.emergency_reserve_mib().ok().flatten())
        .unwrap_or_else(default_reserve_mib)
}
