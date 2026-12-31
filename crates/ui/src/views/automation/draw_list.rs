//! The rules, the variables and the runs.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{div, prelude::*, AnyElement, Context, Div, FontWeight, Role, SharedString, Stateful};
use openrecord_application::services::automation::{
    AutomationService, AutomationStatus, HistoryEntry,
};
use openrecord_domain::automation::{limits, Automation, Rule};
use openrecord_domain::ids::RuleId;

use super::controls::{line, word};
use super::draw_checks::NAME;
use super::{words, AutomationView, Said, RUNS_SHOWN};
use crate::components::{status_pill, ButtonKind};
use crate::locale::{say, say_with, Key};
use crate::theme::Palette;
use crate::tokens::{px, spacing};
use crate::views::settings::{error_note, note, row, section_title, settings_panel};

impl AutomationView {
    /// The list, from top to bottom.
    pub(super) fn list(
        &mut self,
        service: &Arc<AutomationService>,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let (rules, status) = (service.rules(), service.status());
        let mut parts = vec![self
            .rules_panel(&rules, &status, service.is_resting(), palette, cx)
            .into_any_element()];
        parts.push(
            self.variables_panel(&rules, &status, palette, cx)
                .into_any_element(),
        );
        parts.push(self.runs_panel(&status, palette, cx).into_any_element());
        parts
    }

    /// What the last change did, announced.
    pub(super) fn said_line(&self, palette: &Palette) -> Option<Stateful<Div>> {
        self.said.as_ref().map(|said| match said {
            Said::Done(sentence) => div()
                .id("automation-said")
                .role(Role::Status)
                .aria_label(sentence.said())
                .child(note(sentence.said(), palette)),
            Said::Wrong(sentence) => error_note("automation-said", sentence.said(), palette),
        })
    }

    fn rules_panel(
        &mut self,
        rules: &Arc<Automation>,
        status: &AutomationStatus,
        resting: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let on = rules.on;
        let all = self.switch(
            "automation-on",
            say(Key::AutomationFollow).to_owned(),
            on,
            palette,
            cx,
            move |view, cx| view.change(move |rules| rules.on = !on, None, |_, _| {}, cx),
        );
        let mut panel = settings_panel(palette)
            .child(section_title(say(Key::AutomationRules), None, palette))
            .child(row(
                say(Key::AutomationFollow),
                say(Key::AutomationFollowNote),
                Some(all),
                palette,
            ));
        if resting {
            panel = panel.child(
                div()
                    .id("automation-resting")
                    .role(Role::Status)
                    .aria_label(say(Key::AutomationResting))
                    .child(note(say(Key::AutomationResting), palette)),
            );
        }
        if rules.rules.is_empty() {
            panel = panel.child(note(say(Key::AutomationEmpty), palette));
        }
        // The groups in the order of their first rule; those without one
        // come first.
        let mut groups: Vec<&str> = vec![""];
        for rule in &rules.rules {
            if !groups.contains(&rule.group.as_str()) {
                groups.push(&rule.group);
            }
        }
        for (place, group) in groups.into_iter().enumerate() {
            let held: Vec<&Rule> = rules.rules.iter().filter(|r| r.group == group).collect();
            if held.is_empty() {
                continue;
            }
            if !group.is_empty() {
                panel = panel.child(self.group_head(group, &held, place, palette, cx));
            }
            let rows: Vec<AnyElement> = held
                .into_iter()
                .map(|rule| self.rule_row(rule, status, palette, cx))
                .collect();
            let name = if group.is_empty() {
                say(Key::AutomationRules).to_owned()
            } else {
                group.to_owned()
            };
            panel = panel.child(
                div()
                    .id(("automation-group", place))
                    .role(Role::List)
                    .aria_label(name)
                    .flex()
                    .flex_col()
                    .gap(px(spacing::S))
                    .children(rows),
            );
        }
        let said = self.said_line(palette);
        panel
            .child(self.list_buttons(rules, palette, cx))
            .children(said)
    }

    /// New, Import and Export.
    fn list_buttons(
        &mut self,
        rules: &Automation,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let mut buttons = line();
        if rules.rules.len() < limits::RULES {
            buttons = buttons
                .child(self.button(
                    "rule-new",
                    (say(Key::AutomationNew), say(Key::AutomationNew).to_owned()),
                    ButtonKind::Primary,
                    palette,
                    cx,
                    Self::new_rule,
                ))
                .child(self.button(
                    "rules-import",
                    (
                        say(Key::AutomationImport),
                        say(Key::AutomationImportName).to_owned(),
                    ),
                    ButtonKind::Secondary,
                    palette,
                    cx,
                    Self::import,
                ));
        }
        if rules.rules.is_empty() {
            return buttons;
        }
        let export = self.button(
            "rules-export",
            (
                say(Key::AutomationExport),
                say(Key::AutomationExportName).to_owned(),
            ),
            ButtonKind::Secondary,
            palette,
            cx,
            Self::export,
        );
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::XS))
            .child(buttons.child(export))
            .child(note(say(Key::AutomationExportNote), palette))
    }

    /// The name of a group and the switch of all its rules.
    fn group_head(
        &mut self,
        group: &str,
        held: &[&Rule],
        place: usize,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let any = held.iter().any(|rule| rule.enabled);
        let name = group.to_owned();
        let switch = self.switch(
            &format!("group-on-{place}"),
            say_with(Key::AutomationGroupSwitch, &[("name", group)]),
            any,
            palette,
            cx,
            move |view, cx| {
                let name = name.clone();
                let turn = move |rules: &mut Automation| {
                    for rule in rules.rules.iter_mut().filter(|rule| rule.group == name) {
                        rule.enabled = !any;
                    }
                };
                view.change(turn, None, |_, _| {}, cx);
            },
        );
        line()
            .pt(px(spacing::S))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(group.to_owned()),
            )
            .child(switch)
    }

    /// A rule: its switch, its name, where it stands, and what can be done
    /// with it.
    fn rule_row(
        &mut self,
        rule: &Rule,
        status: &AutomationStatus,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let id = rule.id;
        let raw = id.get();
        let slots = [("name", rule.name.as_str())];
        let (stands, tone) = words::standing(rule, status.rules.get(&id));
        let switch = (!rule.is_macro()).then(|| {
            let on = rule.enabled;
            self.switch(
                &format!("rule-on-{raw}"),
                say_with(Key::AutomationRuleSwitch, &slots),
                on,
                palette,
                cx,
                move |view, cx| {
                    let turn = move |rules: &mut Automation| {
                        if let Some(rule) = rules.rule_mut(id) {
                            rule.enabled = !on;
                        }
                    };
                    view.change(turn, None, |_, _| {}, cx);
                },
            )
        });
        let buttons = if self.deleting == Some(id) {
            self.delete_question(id, &rule.name, palette, cx)
        } else {
            self.rule_buttons(rule, palette, cx)
        };
        div()
            .id(("automation-rule", raw))
            .role(Role::ListItem)
            .aria_label(format!("{}. {}", rule.name, say(stands)))
            .child(
                line()
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(NAME))
                            .font_weight(FontWeight::MEDIUM)
                            .child(rule.name.clone()),
                    )
                    .child(status_pill(say(stands), tone, palette))
                    .children(switch)
                    .children(buttons),
            )
            .into_any_element()
    }

    fn rule_buttons(
        &mut self,
        rule: &Rule,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let id = rule.id;
        let raw = id.get();
        let slots = [("name", rule.name.as_str())];
        let mut buttons = Vec::new();
        if !rule.then.is_empty() {
            buttons.push(self.button(
                &format!("rule-run-{raw}"),
                (
                    say(Key::AutomationRun),
                    say_with(Key::AutomationRunName, &slots),
                ),
                ButtonKind::Quiet,
                palette,
                cx,
                move |view, _| {
                    if let Some(service) = &view.service {
                        service.run_now(id);
                    }
                },
            ));
        }
        let edited = rule.clone();
        buttons.push(self.button(
            &format!("rule-edit-{raw}"),
            (
                say(Key::AutomationEdit),
                say_with(Key::AutomationEditName, &slots),
            ),
            ButtonKind::Secondary,
            palette,
            cx,
            move |view, cx| view.edit_rule(edited.clone(), false, cx),
        ));
        buttons.push(self.button(
            &format!("rule-delete-{raw}"),
            (
                say(Key::AutomationDelete),
                say_with(Key::AutomationDeleteName, &slots),
            ),
            ButtonKind::Quiet,
            palette,
            cx,
            move |view, cx| {
                view.deleting = Some(id);
                view.pending_focus = Some(view.handle(&format!("rule-keep-{raw}"), cx));
                cx.notify();
            },
        ));
        buttons
    }

    /// Asked once, as a rule cannot be brought back.
    fn delete_question(
        &mut self,
        id: RuleId,
        name: &str,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let raw = id.get();
        let keep = self.button(
            &format!("rule-keep-{raw}"),
            (
                say(Key::AutomationKeep),
                say_with(Key::AutomationKeepName, &[("name", name)]),
            ),
            ButtonKind::Quiet,
            palette,
            cx,
            move |view, cx| {
                view.deleting = None;
                view.pending_focus = Some(view.handle(&format!("rule-delete-{raw}"), cx));
                cx.notify();
            },
        );
        let delete = self.button(
            &format!("rule-delete-now-{raw}"),
            (
                say(Key::AutomationDeleteNow),
                say_with(Key::AutomationDeleteNowName, &[("name", name)]),
            ),
            ButtonKind::Danger,
            palette,
            cx,
            move |view, cx| {
                view.change(
                    move |rules| rules.rules.retain(|rule| rule.id != id),
                    None,
                    |view, cx| view.pending_focus = Some(view.handle("rule-new", cx)),
                    cx,
                );
            },
        );
        vec![
            word(say(Key::AutomationDeleteQuestion), palette).into_any_element(),
            keep,
            delete,
        ]
    }

    /// Each variable with its value now, and the fields of a new one.
    fn variables_panel(
        &mut self,
        rules: &Automation,
        status: &AutomationStatus,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let mut panel = settings_panel(palette)
            .child(section_title(say(Key::AutomationVariables), None, palette))
            .child(note(say(Key::AutomationVariablesNote), palette));
        for variable in &rules.variables {
            let now = status.variables.get(&variable.name);
            let about = say_with(
                Key::AutomationVariableLine,
                &[
                    ("start", variable.value.as_str()),
                    ("now", now.unwrap_or(&variable.value).as_str()),
                ],
            );
            let name = variable.name.clone();
            let take_out = self.button(
                &format!("variable-remove-{name}"),
                (
                    say(Key::AutomationDelete),
                    say_with(Key::AutomationDeleteVariable, &[("name", &name)]),
                ),
                ButtonKind::Quiet,
                palette,
                cx,
                move |view, cx| {
                    let name = name.clone();
                    let remove =
                        move |rules: &mut Automation| rules.variables.retain(|v| v.name != name);
                    view.change(remove, None, |_, _| {}, cx);
                },
            );
            panel = panel.child(row(variable.name.clone(), about, Some(take_out), palette));
        }
        if rules.variables.len() >= limits::VARIABLES {
            return panel;
        }
        let name = self.field(
            "variable-name",
            || say(Key::AutomationVariableName).to_owned(),
            "",
            NAME,
            cx,
            Rc::new(|_, _| true),
        );
        let value = self.field(
            "variable-value",
            || say(Key::AutomationVariableStart).to_owned(),
            "",
            NAME,
            cx,
            Rc::new(|_, _| true),
        );
        let add = self.button(
            "variable-add",
            (
                say(Key::AutomationAddVariable),
                say(Key::AutomationAddVariableName).to_owned(),
            ),
            ButtonKind::Secondary,
            palette,
            cx,
            Self::add_variable,
        );
        panel.child(
            line()
                .child(word(say(Key::AutomationVariableName), palette))
                .child(name)
                .child(word(say(Key::AutomationVariableStart), palette))
                .child(value)
                .child(add),
        )
    }

    /// The last runs, the newest first.
    fn runs_panel(
        &mut self,
        status: &AutomationStatus,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let panel = settings_panel(palette)
            .child(section_title(say(Key::AutomationHistory), None, palette))
            .child(note(say(Key::AutomationHistoryNote), palette));
        if status.history.is_empty() {
            return panel.child(note(say(Key::AutomationNoRun), palette));
        }
        let shown = if self.all_runs {
            status.history.len()
        } else {
            RUNS_SHOWN
        };
        let runs = status.history.iter().rev().take(shown);
        let rows: Vec<_> = runs.map(|entry| run_row(entry, palette)).collect();
        let more = (status.history.len() > RUNS_SHOWN).then(|| {
            let label = if self.all_runs {
                Key::AutomationFewerRuns
            } else {
                Key::AutomationAllRuns
            };
            self.button(
                "runs-more",
                (say(label), say(label).to_owned()),
                ButtonKind::Quiet,
                palette,
                cx,
                |view, cx| {
                    view.all_runs = !view.all_runs;
                    cx.notify();
                },
            )
        });
        panel
            .child(
                div()
                    .id("automation-runs")
                    .role(Role::List)
                    .aria_label(say(Key::AutomationHistory))
                    .flex()
                    .flex_col()
                    .gap(px(spacing::S))
                    .children(rows),
            )
            .children(more)
    }
}

fn run_row(entry: &HistoryEntry, palette: &Palette) -> Stateful<Div> {
    let (what, outcome) = words::run(entry);
    div()
        .id(SharedString::from(format!("automation-run-{}", entry.id)))
        .role(Role::ListItem)
        .aria_label(format!("{what} {outcome}"))
        .flex()
        .flex_col()
        .child(what)
        .child(note(outcome, palette))
}
