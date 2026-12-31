//! The editor of one rule: its name, IF, THEN, ELSE and when it may run.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{div, prelude::*, AnyElement, Context, Div, Role};
use openrecord_application::services::automation::AutomationService;
use openrecord_domain::automation::{limits, Branch, Rule};

use super::choices::Choices;
use super::controls::{line, word};
use super::draft::{parse_seconds, seconds_text};
use super::draw_checks::{NAME, NUMBER};
use super::{words, AutomationView};
use crate::components::{status_pill, ButtonKind, FieldMessage};
use crate::locale::{say, Key};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, spacing};
use crate::views::settings::{error_note, note, row, section_title, settings_panel};

impl AutomationView {
    /// The editor, from top to bottom.
    pub(super) fn editor(
        &mut self,
        service: &Arc<AutomationService>,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let Some(rule) = self.editing.as_ref().map(|editing| editing.rule.clone()) else {
            return Vec::new();
        };
        let choices = Choices::of(cx.global::<UiServices>(), &service.rules(), rule.id);
        let status = service.status();
        let reading = status.draft.clone().unwrap_or_default();
        // The answers of the draft before the last change are of no use.
        let answers = if reading.checks.len() == rule.when.checks().len() {
            reading.checks
        } else {
            Vec::new()
        };
        let mut when =
            settings_panel(palette).child(section_title(say(Key::AutomationIf), None, palette));
        if rule.is_macro() {
            when = when.child(note(say(Key::AutomationMacroNote), palette));
        } else {
            let (truth, tone) = words::truth(reading.truth.filter(|_| !answers.is_empty()));
            when = when.child(
                line()
                    .child(word(say(Key::AutomationNow), palette))
                    .child(status_pill(say(truth), tone, palette)),
            );
        }
        if self.editing.as_ref().is_some_and(|editing| editing.moved) {
            when = when.child(note(say(Key::AutomationMoved), palette));
        }
        if !choices.programs {
            when = when.child(note(say(Key::AutomationNoPrograms), palette));
        }
        let group = self.group(
            &rule.when,
            &Vec::new(),
            &mut answers.into_iter(),
            &choices,
            palette,
            cx,
        );
        let mut parts = vec![
            self.editor_head(&rule, palette, cx).into_any_element(),
            when.child(group).into_any_element(),
        ];
        for branch in [Branch::Then, Branch::Else] {
            if branch == Branch::Else && rule.is_macro() && rule.otherwise.is_empty() {
                continue;
            }
            let steps = self.steps(rule.steps(branch), branch, &choices, palette, cx);
            let about = match branch {
                Branch::Then => Key::AutomationThenNote,
                Branch::Else => Key::AutomationElseNote,
            };
            parts.push(
                settings_panel(palette)
                    .child(section_title(say(words::branch(branch)), None, palette))
                    .child(note(say(about), palette))
                    .child(steps)
                    .into_any_element(),
            );
        }
        if !rule.is_macro() {
            parts.push(self.when_it_runs(&rule, palette, cx).into_any_element());
        }
        parts.push(self.editor_foot(&rule, palette, cx).into_any_element());
        parts
    }

    /// The way back, the name and the group.
    fn editor_head(&mut self, rule: &Rule, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let back = self.button(
            "rule-back",
            (
                say(Key::AutomationBack),
                say(Key::AutomationBack).to_owned(),
            ),
            ButtonKind::Quiet,
            palette,
            cx,
            Self::close_editor,
        );
        let name = self.field(
            "rule-name",
            || say(Key::AutomationName).to_owned(),
            &rule.name,
            2.0 * NAME,
            cx,
            Rc::new(|rule, text| {
                text.clone_into(&mut rule.name);
                !text.trim().is_empty() && text.chars().count() <= limits::NAME
            }),
        );
        let group = self.field(
            "rule-group",
            || say(Key::AutomationGroup).to_owned(),
            &rule.group,
            NAME,
            cx,
            Rc::new(|rule, text| {
                text.clone_into(&mut rule.group);
                text.chars().count() <= limits::NAME
            }),
        );
        let labelled = |key: Key, input: Div| {
            crate::components::field(say(key), input, FieldMessage::None, palette)
        };
        settings_panel(palette).child(line().child(back)).child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(spacing::M))
                .child(labelled(Key::AutomationName, name))
                .child(labelled(Key::AutomationGroup, group)),
        )
    }

    /// The start and the cooldown.
    fn when_it_runs(&mut self, rule: &Rule, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let start = self.switch(
            "rule-at-start",
            say(Key::AutomationAtStart).to_owned(),
            rule.at_start,
            palette,
            cx,
            |view, cx| {
                if let Some(editing) = &mut view.editing {
                    editing.rule.at_start = !editing.rule.at_start;
                    view.edited(cx);
                }
            },
        );
        let cooldown = self.field(
            "rule-cooldown",
            || say(Key::AutomationCooldown).to_owned(),
            &seconds_text(rule.cooldown_ms),
            NUMBER,
            cx,
            Rc::new(|rule, text| {
                let read = parse_seconds(text).filter(|ms| *ms <= limits::LONGEST_MS);
                if let Some(ms) = read {
                    rule.cooldown_ms = ms;
                }
                read.is_some()
            }),
        );
        let cooldown = line()
            .child(cooldown)
            .child(word(say(Key::AutomationSeconds), palette));
        settings_panel(palette)
            .child(section_title(say(Key::AutomationRuns), None, palette))
            .child(row(
                say(Key::AutomationAtStart),
                say(Key::AutomationAtStartNote),
                Some(start),
                palette,
            ))
            .child(row(
                say(Key::AutomationCooldown),
                say(Key::AutomationCooldownNote),
                Some(cooldown.into_any_element()),
                palette,
            ))
    }

    /// What is wrong, Cancel and Save.
    fn editor_foot(&mut self, rule: &Rule, palette: &Palette, cx: &mut Context<'_, Self>) -> Div {
        let wrong = if self.wrong.is_empty() {
            rule.check().err().map(words::problem)
        } else {
            Some(Key::AutomationWrongField)
        };
        let cancel = self.button(
            "rule-cancel",
            (
                say(Key::AutomationCancel),
                say(Key::AutomationCancel).to_owned(),
            ),
            ButtonKind::Quiet,
            palette,
            cx,
            Self::close_editor,
        );
        let save = wrong.is_none().then(|| {
            self.button(
                "rule-save",
                (
                    say(Key::AutomationSave),
                    say(Key::AutomationSave).to_owned(),
                ),
                ButtonKind::Primary,
                palette,
                cx,
                Self::save_rule,
            )
        });
        let said = self.said_line(palette);
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .children(wrong.map(|wrong| {
                // Known as the rule is made: a status, not an alarm.
                error_note("rule-wrong", say(wrong), palette)
                    .role(Role::Status)
                    .aria_label(say(wrong))
            }))
            .children(said)
            .child(line().children(save).child(cancel))
    }
}
