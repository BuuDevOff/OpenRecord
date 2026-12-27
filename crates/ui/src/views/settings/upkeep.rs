//! What Open Record writes besides recordings (ADR-0344): on the Recovery
//! page the folder for repaired copies (`upkeep/copies.rs`) and the size
//! of the emergency reserve (`upkeep/reserve.rs`), on the Privacy page the
//! crash logs and how long files are kept (`upkeep/own_files.rs`).
//!
//! Every read of the disk and every save runs on the background executor,
//! one at a time for each section.

mod copies;
mod own_files;
mod reserve;
#[cfg(test)]
pub(super) mod tests;

use std::ops::RangeInclusive;

use gpui::{prelude::*, App, Context, Div, Entity, Role, Stateful, Subscription};

use super::SettingsView;
use crate::components::{
    button, field, ButtonKind, FieldMessage, FieldState, TextInput, TextInputEvent,
};
use crate::locale::{self, fill, text, Key, Language};
use crate::theme::Palette;
use crate::tokens::radius;

/// Room in a number field: more than any valid number, so that a long
/// paste is reported rather than cut to a number that passes.
const FIELD_BYTES: usize = 16;

/// The state of the four sections.
#[derive(Debug, Default)]
pub(super) struct UpkeepSections {
    copies: copies::CopiesRow,
    reserve: reserve::ReserveSection,
    own_files: own_files::OwnFilesSection,
}

impl UpkeepSections {
    /// The page is being left: what was read from the disk is read again
    /// next time, and an open question is closed. A call in flight goes
    /// on.
    pub(super) fn forget(&mut self) {
        self.copies.forget();
        self.own_files.forget();
    }
}

/// The whole number typed as `typed`, within `bounds`, or why it cannot be
/// used.
fn parse_number(typed: &str, bounds: &RangeInclusive<u32>) -> Result<u32, Key> {
    let typed = typed.trim();
    if typed.is_empty() || !typed.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Key::NumberWhole);
    }
    // Digits only: a parse can fail only on a number too large.
    typed
        .parse()
        .ok()
        .filter(|number| bounds.contains(number))
        .ok_or(Key::NumberBounds)
}

/// `key` with the ends of `bounds` in its `{min}` and `{max}`.
fn within(key: Key, bounds: &RangeInclusive<u32>, language: Language) -> String {
    fill(
        key,
        language,
        &[
            ("min", &bounds.start().to_string()),
            ("max", &bounds.end().to_string()),
        ],
    )
}

/// What a number field does when it is edited or submitted.
type OnNumber = fn(&mut SettingsView, &TextInputEvent, &mut Context<'_, SettingsView>);

/// A field for a whole number, checked as it is typed.
#[derive(Debug)]
struct NumberField {
    input: Entity<TextInput>,
    label: Key,
    /// The language its accessible name is in.
    language: Language,
    bounds: RangeInclusive<u32>,
    _events: Subscription,
}

impl NumberField {
    /// A field labelled `label` holding `value`.
    fn new(
        value: u32,
        label: Key,
        bounds: RangeInclusive<u32>,
        on: OnNumber,
        cx: &mut Context<'_, SettingsView>,
    ) -> Self {
        let language = locale::language(cx);
        let input = cx.new(|cx| {
            TextInput::plain("", text(label, language), FIELD_BYTES, cx)
                .with_text(&value.to_string())
        });
        let events = cx.subscribe(&input, move |view, _, event: &TextInputEvent, cx| {
            on(view, event, cx);
            cx.notify();
        });
        Self {
            input,
            label,
            language,
            bounds,
            _events: events,
        }
    }

    /// The number typed, or why it cannot be used.
    fn number(&self, cx: &App) -> Result<u32, Key> {
        parse_number(self.input.read(cx).text(), &self.bounds)
    }

    /// The field, with `help` under it or what is wrong with the number.
    fn draw(&mut self, help: Key, palette: &Palette, cx: &mut Context<'_, SettingsView>) -> Div {
        let language = locale::language(cx);
        let number = self.number(cx);
        let renamed = self.language != language;
        self.language = language;
        let label = text(self.label, language);
        self.input.update(cx, |input, cx| {
            if renamed {
                input.set_labels("", label, cx);
            }
            input.set_state(
                if number.is_err() {
                    FieldState::Invalid
                } else {
                    FieldState::Normal
                },
                cx,
            );
        });
        let message = match number {
            Ok(_) => FieldMessage::Help(within(help, &self.bounds, language).into()),
            Err(problem) => FieldMessage::Error(within(problem, &self.bounds, language).into()),
        };
        field(label, self.input.clone(), message, palette)
    }
}

impl SettingsView {
    /// A button of these sections; one that cannot be pressed takes no
    /// focus and should get no click handler.
    fn upkeep_button(
        &mut self,
        id: &'static str,
        label: Key,
        kind: ButtonKind,
        enabled: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let label = text(label, locale::language(cx));
        let element = button(id, label, kind, !enabled, palette)
            .role(Role::Button)
            .aria_label(label);
        if !enabled {
            return element;
        }
        let focus = self.focus.get(id, 0, cx);
        self.focusable(element, &focus, radius::MD, palette)
    }
}
