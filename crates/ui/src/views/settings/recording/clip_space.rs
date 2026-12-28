//! The space limit of the Saved clips section (`TASK.md` 18.4d,
//! ADR-0389): a switch, off by default, and the space in GB. Not offered
//! where Open Record reaches no recycle bin: the oldest clips would have
//! nowhere to go.

use gpui::{div, prelude::*, Context, Div, Entity, Subscription};
use openrecord_application::ports::preferences::ClipPreferences;

use crate::components::{
    button, field, ButtonKind, FieldMessage, FieldState, TextInput, TextInputEvent,
};
use crate::locale::{self, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};
use crate::views::settings::page::note;
use crate::views::settings::SettingsView;

/// The focus names of the controls, in Tab order.
pub(in crate::views::settings) const LIMIT: &str = "recording-clips-limit";
/// Saves the limit typed.
pub(in crate::views::settings) const LIMIT_SAVE: &str = "recording-clips-limit-save";

/// The limit the switch starts with, in GB.
pub(in crate::views::settings) const FIRST_LIMIT: u32 = 50;

/// Room in the field; see `output.rs`.
const FIELD_BYTES: usize = 16;

/// The field of the limit, while there is one.
#[derive(Debug, Default)]
pub(in crate::views::settings) struct LimitPart {
    field: Option<(Entity<TextInput>, Subscription)>,
    /// The language it is named in.
    language: Language,
}

impl LimitPart {
    /// The field, once made.
    #[cfg(test)]
    pub(in crate::views::settings) fn input(&self) -> Option<&Entity<TextInput>> {
        self.field.as_ref().map(|(input, _)| input)
    }
}

/// The limit typed as `typed`, if it can be used.
pub(in crate::views::settings) fn parse_limit(typed: &str) -> Option<u32> {
    let typed = typed.trim();
    let digits = !typed.is_empty() && typed.bytes().all(|byte| byte.is_ascii_digit());
    let limit = digits.then(|| typed.parse().ok()).flatten();
    limit.filter(|gib| (1..=ClipPreferences::MAX_GIB).contains(gib))
}

impl SettingsView {
    fn typed_limit(&self, cx: &Context<'_, Self>) -> Option<u32> {
        let (input, _) = self.recording.limit.field.as_ref()?;
        parse_limit(input.read(cx).text())
    }

    fn save_typed_limit(&mut self, cx: &mut Context<'_, Self>) {
        // The field already shows why a value is refused.
        if let Some(gib) = self.typed_limit(cx) {
            self.save_clips(move |clips| clips.max_gib = Some(gib), cx);
        }
    }

    fn make_limit_field(&mut self, gib: u32, cx: &mut Context<'_, Self>) {
        let language = locale::language(cx);
        let input = cx.new(|cx| {
            TextInput::plain("", text(Key::ClipLimitField, language), FIELD_BYTES, cx)
                .with_text(&gib.to_string())
        });
        let events = cx.subscribe(
            &input,
            |view, input, event: &TextInputEvent, cx| match event {
                TextInputEvent::Submitted => view.save_typed_limit(cx),
                TextInputEvent::Changed => {
                    let state = if view.typed_limit(cx).is_some() {
                        FieldState::Normal
                    } else {
                        FieldState::Invalid
                    };
                    input.update(cx, |input, cx| input.set_state(state, cx));
                    cx.notify();
                }
                TextInputEvent::Cancelled => {}
            },
        );
        self.recording.limit = LimitPart {
            field: Some((input, events)),
            language,
        };
    }

    /// The part about space; `None` without a recycle bin.
    pub(super) fn clip_limit(
        &mut self,
        clips: &ClipPreferences,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let media = &cx.try_global::<UiServices>()?.media;
        media.book.as_ref()?;
        media
            .files
            .as_ref()
            .filter(|files| !files.trash_unsupported())?;
        let language = locale::language(cx);
        let say = |key| text(key, language);
        let limit = clips.max_gib;
        let switch = self.selection_switch(
            LIMIT,
            0,
            say(Key::ClipLimit).into(),
            limit.is_some(),
            palette,
            cx,
            move |view, cx| {
                let next = limit.is_none().then_some(FIRST_LIMIT);
                view.save_clips(move |clips| clips.max_gib = next, cx);
            },
        );
        if limit.is_none() {
            self.recording.limit.field = None;
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(spacing::S))
                .child(switch)
                .child(note(say(Key::ClipLimitHelp), palette))
                .children(limit.map(|gib| self.limit_field(gib, palette, cx))),
        )
    }

    fn limit_field(&mut self, gib: u32, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let language = locale::language(cx);
        let say = |key| text(key, language);
        if self.recording.limit.field.is_none() {
            self.make_limit_field(gib, cx);
        }
        let typed = self.typed_limit(cx);
        let part = &mut self.recording.limit;
        let relabel = std::mem::replace(&mut part.language, language) != language;
        let input = part.field.as_ref().map(|(input, _)| input.clone());
        if let Some(input) = input.as_ref().filter(|_| relabel) {
            input.update(cx, |input, cx| {
                input.set_labels("", say(Key::ClipLimitField), cx);
            });
        }
        let message = if typed.is_some() {
            FieldMessage::Help(say(Key::ClipLimitFieldHelp).into())
        } else {
            FieldMessage::Error(say(Key::ClipLimitRange).into())
        };
        let can_save = typed.is_some_and(|typed| typed != gib);
        let save = button(
            LIMIT_SAVE,
            say(Key::CommonSave),
            ButtonKind::Secondary,
            !can_save,
            palette,
        );
        let save = if can_save {
            let focus = self.focus.get(LIMIT_SAVE, 0, cx);
            self.focusable(save, &focus, radius::MD, palette)
                .on_click(cx.listener(|view, _, window, cx| {
                    // The button goes once it is saved.
                    if let Some((input, _)) = view.recording.limit.field.as_ref() {
                        let input = gpui::Focusable::focus_handle(input.read(cx), cx);
                        window.focus(&input, cx);
                    }
                    view.save_typed_limit(cx);
                }))
        } else {
            save
        };
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .children(input.map(|input| field(say(Key::ClipLimitField), input, message, palette)))
            .child(div().flex().justify_end().child(save))
    }
}
