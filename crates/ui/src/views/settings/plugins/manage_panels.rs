//! The panels of the Plugins page that install, update, go back and
//! uninstall (ADR-0290; the actions are in `manage.rs`): the Install a
//! plugin panel, a row's buttons, and the questions.
//!
//! The question before an install shows who publishes the plugin, its
//! version, its identifier, who vouches for its signature and every
//! permission it asks for, elevated first, with those the installed
//! version did not ask for marked. For a plugin that runs as a program it
//! says so, and waits for the box to be ticked, as it does for one nobody
//! vouches for, after a warning (ADR-0448). Cancel, or Escape, closes
//! a question and changes nothing.

use crate::views::settings::page::{section_title, settings_panel};
use std::path::PathBuf;

use gpui::{
    div, prelude::*, AnyElement, App, Context, Div, FontWeight, KeyDownEvent, Role, SharedString,
    Toggled,
};
use openrecord_application::ports::plugin_host::{InstalledPlugin, PluginTrust, SignatureState};
use openrecord_application::services::plugin_catalog::{is_on, InstallChange, PlannedInstall};
use openrecord_domain::plugin::{PluginId, PluginVersion};

use super::manage::{may_confirm, needs_check_box, prompt_of, Question, Row, Task};
use super::permission_text;
use crate::components::{button, ButtonKind};
use crate::locale::{fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{font_size, px, radius, spacing};
use crate::views::settings::page::{error_note, note};
use crate::views::settings::SettingsView;

/// The focus name of Install from a file.
pub(super) const INSTALL_FOCUS: &str = "plugin-install";
/// The focus name of Open plugins folder.
const FOLDER_FOCUS: &str = "plugins-open-folder";
/// The focus name of a row's Update from a file.
pub(super) const UPDATE_FOCUS: &str = "plugin-update";
/// The focus name of a row's Go back.
pub(super) const ROLL_BACK_FOCUS: &str = "plugin-roll-back";
/// The focus name of a row's Uninstall.
pub(super) const UNINSTALL_FOCUS: &str = "plugin-uninstall";
/// The focus name of the question's box.
pub(super) const CHECK_FOCUS: &str = "plugin-question-check";
/// The focus name of the question's Cancel.
pub(super) const CANCEL_FOCUS: &str = "plugin-question-cancel";
/// The focus name of the question's confirm button.
pub(super) const CONFIRM_FOCUS: &str = "plugin-question-confirm";

/// The side of a box to tick.
const BOX: f32 = 18.0;

/// A button of these panels.
pub(super) struct Spec {
    /// Its element identifier, also its selector in tests.
    pub(super) id: SharedString,
    pub(super) label: SharedString,
    pub(super) kind: ButtonKind,
    pub(super) enabled: bool,
    /// Its focus name and number.
    pub(super) focus: (&'static str, u64),
}

/// `words` on a line of its own, in `color`.
pub(super) fn line(words: impl Into<SharedString>, color: gpui::Hsla) -> Div {
    div()
        .text_size(px(font_size::BODY))
        .text_color(color)
        .child(words.into())
}

/// The question's title for `plan`.
fn title_of(plan: &PlannedInstall, language: Language) -> String {
    let manifest = &plan.shown.manifest;
    let version = manifest.version.to_string();
    let (key, from) = match plan.change {
        InstallChange::New => (Key::PluginsReviewNew, None),
        InstallChange::Update { from } => (Key::PluginsReviewUpdate, Some(from)),
        InstallChange::Repair => (Key::PluginsReviewRepair, None),
        InstallChange::Older { from } => (Key::PluginsReviewOlder, Some(from)),
    };
    let from = from.map_or_else(String::new, |from| from.to_string());
    fill(
        key,
        language,
        &[
            ("name", &manifest.name),
            ("version", &version),
            ("from", &from),
        ],
    )
}

/// Who vouches for the package of `plan`.
fn signature_text(plan: &PlannedInstall, language: Language) -> String {
    match plan.shown.signature {
        SignatureState::Registry => text(Key::PluginsReviewSignedRegistry, language).to_owned(),
        SignatureState::TrustedKey => fill(
            Key::PluginsReviewSignedByPublisher,
            language,
            &[(
                "signer",
                plan.shown
                    .signer
                    .as_deref()
                    .unwrap_or(&plan.shown.manifest.publisher),
            )],
        ),
        SignatureState::Unsigned => text(Key::PluginsReviewUnsigned, language).to_owned(),
        SignatureState::UnknownKey => text(Key::PluginsReviewUnknownKey, language).to_owned(),
    }
}

/// The facts and the permissions the question before an install shows,
/// one line each, in order.
pub(super) fn review_lines(
    plan: &PlannedInstall,
    language: Language,
) -> (Vec<String>, Vec<String>) {
    let manifest = &plan.shown.manifest;
    let mut facts = vec![
        fill(
            Key::PluginsBy,
            language,
            &[
                ("publisher", &manifest.publisher),
                ("version", &manifest.version.to_string()),
            ],
        ),
        fill(
            Key::PluginsReviewIdentifier,
            language,
            &[("id", manifest.id.as_str())],
        ),
        signature_text(plan, language),
    ];
    if let InstallChange::Update { from } | InstallChange::Older { from } = plan.change {
        facts.push(fill(
            Key::PluginsRollback,
            language,
            &[("version", &from.to_string())],
        ));
    }
    if plan.restarts {
        facts.push(text(Key::PluginsStoppedFirst, language).to_owned());
    } else if plan.change == InstallChange::New {
        facts.push(text(Key::PluginsReviewStaysOff, language).to_owned());
    }
    let permissions = prompt_of(plan)
        .lines
        .iter()
        .map(|line| {
            let permission = permission_text(line.capability, language);
            if plan.added.contains(&line.capability) {
                fill(
                    Key::PluginsReviewAdded,
                    language,
                    &[("permission", &permission)],
                )
            } else {
                permission
            }
        })
        .collect();
    (facts, permissions)
}

/// The folder of the plugins, if the services name one.
fn plugins_folder(cx: &App) -> Option<PathBuf> {
    cx.try_global::<UiServices>()
        .and_then(|services| services.plugins_folder.clone())
}

/// Open the folder of the plugins in the file manager. The host made it at
/// the start.
fn open_plugins_folder(cx: &App) {
    if let Some(folder) = plugins_folder(cx) {
        cx.open_with_system(&folder);
    }
}

impl SettingsView {
    /// The Install a plugin panel: what to pick, its button, and the
    /// question or the outcome of an install that started here.
    pub(super) fn install_panel(
        &mut self,
        trust: PluginTrust,
        palette: &Palette,
        language: Language,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let mut panel = settings_panel(palette)
            .child(section_title(
                text(Key::PluginsInstallTitle, language),
                None,
                palette,
            ))
            .child(line(
                text(Key::PluginsInstallBody, language),
                palette.text_muted,
            ));
        if trust.unreadable {
            let said = text(Key::PluginsTrustUnreadable, language);
            let said = error_note("plugins-trust-unreadable", said, palette);
            #[cfg(test)]
            let said = said.debug_selector(|| "plugins-trust-unreadable".to_owned());
            panel = panel.child(said);
        } else if trust.publishers == 0 && !trust.registry {
            let said = note(text(Key::PluginsInstallNoTrust, language), palette);
            #[cfg(test)]
            let said = said.debug_selector(|| "plugins-no-trust".to_owned());
            panel = panel.child(said);
        }
        panel = panel.children(self.outcome_note(false, language, palette));
        let question = self
            .plugins
            .manage
            .question
            .clone()
            .filter(|question| question.row().is_none());
        let action = if let Some(question) = question {
            self.question_panel(&question, palette, language, cx)
        } else {
            let label = match &self.plugins.manage.task {
                Some(Task::Checking(None)) => Key::PluginsInstallChecking,
                Some(Task::Installing(None)) => Key::PluginsInstalling,
                _ => Key::PluginsInstallButton,
            };
            let spec = Spec {
                id: "plugin-install".into(),
                label: text(label, language).into(),
                kind: ButtonKind::Secondary,
                enabled: !self.plugins.occupied(),
                focus: (INSTALL_FOCUS, 0),
            };
            let folder = plugins_folder(cx).map(|_| Spec {
                id: "plugins-open-folder".into(),
                label: text(Key::PluginsOpenFolder, language).into(),
                kind: ButtonKind::Secondary,
                enabled: true,
                focus: (FOLDER_FOCUS, 0),
            });
            div()
                .flex()
                .flex_wrap()
                .gap(px(spacing::S))
                .child(self.manage_button(spec, palette, cx, |view, cx| {
                    view.pick_plugin(None, cx);
                }))
                .children(folder.map(|spec| {
                    self.manage_button(spec, palette, cx, |_, cx| open_plugins_folder(cx))
                }))
                .into_any_element()
        };
        panel.child(action).into_any_element()
    }

    /// How the last action ended, if it started from a row (`from_row`)
    /// or from the install panel.
    pub(super) fn outcome_note(
        &self,
        from_row: bool,
        language: Language,
        palette: &Palette,
    ) -> Option<AnyElement> {
        let (row, outcome) = self.plugins.manage.outcome.as_ref()?;
        if *row != from_row {
            return None;
        }
        let said = outcome.said(language);
        let drawn = if outcome.is_failure() {
            error_note("plugins-outcome", said, palette)
        } else {
            line(said.clone(), palette.text)
                .id("plugins-outcome")
                .role(Role::Status)
                .aria_label(SharedString::from(said))
        };
        #[cfg(test)]
        let drawn = drawn.debug_selector(|| "plugins-outcome".to_owned());
        Some(drawn.into_any_element())
    }

    /// The question asked in the row of the plugin `id`, if one is.
    pub(super) fn row_question(
        &mut self,
        id: &PluginId,
        palette: &Palette,
        language: Language,
        cx: &mut Context<'_, Self>,
    ) -> Option<AnyElement> {
        let question = self.plugins.manage.question.clone()?;
        let asked_here = question.row().is_some_and(|row| row.id == *id && !row.news);
        asked_here.then(|| self.question_panel(&question, palette, language, cx))
    }

    /// The buttons of the row `index` beside Turn on: Update from a file,
    /// Go back when a version is kept, and Uninstall, each said as under
    /// way while it is.
    pub(super) fn row_buttons(
        &mut self,
        index: u64,
        plugin: &InstalledPlugin,
        palette: &Palette,
        language: Language,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let id = &plugin.manifest.id;
        let row = Row::of(index, plugin);
        let enabled = !self.plugins.occupied();
        let task = self.plugins.manage.task.clone();
        let mut buttons = Vec::new();

        let label = match &task {
            Some(Task::Checking(Some(row))) if row.id == *id => Key::PluginsInstallChecking,
            Some(Task::Installing(Some(row))) if row.id == *id => Key::PluginsInstalling,
            _ => Key::PluginsUpdateButton,
        };
        let spec = Spec {
            id: format!("plugin-update-{id}").into(),
            label: text(label, language).into(),
            kind: ButtonKind::Quiet,
            enabled,
            focus: (UPDATE_FOCUS, index),
        };
        let picked = row.clone();
        buttons.push(self.manage_button(spec, palette, cx, move |view, cx| {
            view.pick_plugin(Some(picked.clone()), cx);
        }));

        if let Some(to) = plugin.previous {
            let label = if matches!(&task, Some(Task::RollingBack(back)) if back == id) {
                text(Key::PluginsRollingBack, language).to_owned()
            } else {
                fill(
                    Key::PluginsRollBackButton,
                    language,
                    &[("version", &to.to_string())],
                )
            };
            let spec = Spec {
                id: format!("plugin-roll-back-{id}").into(),
                label: label.into(),
                kind: ButtonKind::Quiet,
                enabled,
                focus: (ROLL_BACK_FOCUS, index),
            };
            let question = Question::RollBack {
                plugin: Box::new(plugin.clone()),
                row: row.clone(),
                to,
            };
            buttons.push(self.manage_button(spec, palette, cx, move |view, cx| {
                view.ask(question.clone(), cx);
            }));
        }

        buttons.push(self.uninstall_button(row, is_on(plugin.status), palette, language, cx));
        buttons
    }

    /// The Uninstall button of `row`, whose plugin is `on` or not.
    fn uninstall_button(
        &mut self,
        row: Row,
        on: bool,
        palette: &Palette,
        language: Language,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let id = &row.id;
        let label = match &self.plugins.manage.task {
            Some(Task::Uninstalling(gone)) if gone == id => Key::PluginsUninstalling,
            _ => Key::PluginsUninstallButton,
        };
        let spec = Spec {
            id: format!("plugin-uninstall-{id}").into(),
            label: text(label, language).into(),
            kind: ButtonKind::Quiet,
            enabled: !self.plugins.occupied(),
            focus: (UNINSTALL_FOCUS, row.index),
        };
        let question = Question::Uninstall {
            row,
            on,
            delete_data: false,
        };
        self.manage_button(spec, palette, cx, move |view, cx| {
            view.ask(question.clone(), cx);
        })
    }

    /// The row of the installed plugin `id` whose files cannot be read:
    /// what is wrong, how to repair it, and Uninstall.
    pub(super) fn unreadable_row(
        &mut self,
        index: u64,
        id: &PluginId,
        palette: &Palette,
        language: Language,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let action = if let Some(question) = self.row_question(id, palette, language, cx) {
            question
        } else {
            let row = Row::unreadable(index, id);
            let button = self.uninstall_button(row, false, palette, language, cx);
            div().flex().child(button).into_any_element()
        };
        let said = fill(
            Key::PluginsFilesUnreadable,
            language,
            &[("id", id.as_str())],
        );
        let row = error_note(format!("plugin-{id}"), said, palette);
        #[cfg(test)]
        let row = row.debug_selector(|| format!("plugin-{id}"));
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .pt(px(spacing::S))
            .child(row)
            .child(action)
    }

    /// `question`, with Cancel and its confirm button.
    pub(super) fn question_panel(
        &mut self,
        question: &Question,
        palette: &Palette,
        language: Language,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let (title, body, confirm) = match question {
            Question::Install { plan, ticked, .. } => (
                title_of(plan, language),
                self.install_question(plan, *ticked, palette, language, cx),
                Key::PluginsReviewAllow,
            ),
            Question::RollBack { plugin, to, .. } => (
                fill(
                    Key::PluginsRollBackTitle,
                    language,
                    &[
                        ("name", &plugin.manifest.name),
                        ("version", &to.to_string()),
                    ],
                ),
                roll_back_question(plugin, *to, palette, language),
                Key::PluginsRollBackConfirm,
            ),
            Question::Uninstall {
                row,
                on,
                delete_data,
            } => {
                let data = text(Key::PluginsUninstallData, language);
                let tick = self.question_box(data, *delete_data, palette, cx);
                (
                    fill(Key::PluginsUninstallTitle, language, &[("name", &row.name)]),
                    uninstall_question(*on, palette, language).child(tick),
                    Key::PluginsUninstallConfirm,
                )
            }
        };
        let cancel = self.manage_button(
            Spec {
                id: "plugin-question-cancel".into(),
                label: text(Key::PluginsConsentCancel, language).into(),
                kind: ButtonKind::Quiet,
                enabled: true,
                focus: (CANCEL_FOCUS, 0),
            },
            palette,
            cx,
            Self::dismiss_question,
        );
        let confirm = self.manage_button(
            Spec {
                id: "plugin-question-confirm".into(),
                label: text(confirm, language).into(),
                kind: if matches!(question, Question::Uninstall { .. }) {
                    ButtonKind::Danger
                } else {
                    ButtonKind::Primary
                },
                enabled: may_confirm(question),
                focus: (CONFIRM_FOCUS, 0),
            },
            palette,
            cx,
            Self::confirm_question,
        );
        let panel = div()
            .id("plugin-question")
            .role(Role::Group)
            .aria_label(SharedString::from(title.clone()))
            .flex()
            .flex_col()
            .gap(px(spacing::M))
            .p(px(spacing::M))
            .rounded(px(radius::MD))
            .border_1()
            .border_color(palette.control_border)
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                    cx.stop_propagation();
                    view.dismiss_question(cx);
                }
            }))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
            .child(body)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .gap(px(spacing::M))
                    .child(cancel)
                    .child(confirm),
            );
        #[cfg(test)]
        let panel = panel.debug_selector(|| "plugin-question".to_owned());
        panel.into_any_element()
    }

    /// What the question before an install shows of `plan`.
    fn install_question(
        &mut self,
        plan: &PlannedInstall,
        ticked: bool,
        palette: &Palette,
        language: Language,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let manifest = &plan.shown.manifest;
        let prompt = prompt_of(plan);
        let (facts, permissions) = review_lines(plan, language);
        let mut body = question_body();
        for fact in facts {
            body = body.child(line(fact, palette.text_muted));
        }
        if permissions.is_empty() {
            body = body.child(note(text(Key::PluginsConsentNothing, language), palette));
        } else {
            body = body.child(fill(
                Key::PluginsConsentIntro,
                language,
                &[("name", &manifest.name), ("publisher", &manifest.publisher)],
            ));
        }
        for permission in permissions {
            body = body.child(
                div()
                    .flex()
                    .gap(px(spacing::S))
                    .child(div().flex_none().text_color(palette.text_faint).child("•"))
                    .child(div().flex_1().min_w_0().child(permission)),
            );
        }
        if prompt.runs_as_program {
            body = body.child(line(
                text(Key::PluginsConsentRunsAsProgram, language),
                palette.error_text,
            ));
        } else {
            let sandboxed = note(text(Key::PluginsConsentRunsSandboxed, language), palette);
            #[cfg(test)]
            let sandboxed = sandboxed.debug_selector(|| "plugin-question-sandboxed".to_owned());
            body = body.child(sandboxed);
        }
        let vouched = plan.shown.signature.is_vouched();
        if !vouched {
            let warning = text(Key::PluginsReviewUnvouched, language);
            let warning = error_note("plugin-question-unvouched", warning, palette);
            body = body.child(warning.aria_label(text(Key::PluginsReviewUnvouched, language)));
        }
        if needs_check_box(plan) {
            let label = text(
                if vouched {
                    Key::PluginsConsentCheckBox
                } else {
                    Key::PluginsReviewUnvouchedBox
                },
                language,
            );
            body = body.child(self.question_box(label, ticked, palette, cx));
        }
        body
    }

    /// The question's box, named `label`.
    fn question_box(
        &mut self,
        label: &'static str,
        ticked: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let focus = self.focus.get(CHECK_FOCUS, 0, cx);
        let drawn = tick_box("plugin-question-check", label, ticked, palette);
        self.focusable(drawn, &focus, radius::SM, palette)
            .on_click(cx.listener(|view, _, _, cx| view.tick_question(cx)))
            .into_any_element()
    }

    /// The button `spec`, which runs `click` when it is enabled.
    pub(super) fn manage_button(
        &mut self,
        spec: Spec,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
        click: impl Fn(&mut Self, &mut Context<'_, Self>) + 'static,
    ) -> AnyElement {
        let Spec {
            id,
            label,
            kind,
            enabled,
            focus: (name, index),
        } = spec;
        let focus = self.focus.get(name, index, cx);
        let drawn = button(id.clone(), label, kind, !enabled, palette);
        let drawn = self.focusable(drawn, &focus, radius::MD, palette);
        #[cfg(test)]
        let drawn = drawn.debug_selector(move || id.to_string());
        if enabled {
            drawn
                .on_click(cx.listener(move |view, _, _, cx| click(view, cx)))
                .into_any_element()
        } else {
            drawn.into_any_element()
        }
    }
}

/// The column a question's lines are laid out in.
fn question_body() -> Div {
    div().flex().flex_col().gap(px(spacing::XS))
}

/// What the question before going back to `to` says.
fn roll_back_question(
    plugin: &InstalledPlugin,
    to: PluginVersion,
    palette: &Palette,
    language: Language,
) -> Div {
    let removed = fill(
        Key::PluginsRollBackBody,
        language,
        &[
            ("version", &to.to_string()),
            ("current", &plugin.manifest.version.to_string()),
        ],
    );
    question_body()
        .child(line(removed, palette.text_muted))
        .when(is_on(plugin.status), |body| {
            body.child(line(
                text(Key::PluginsStoppedFirst, language),
                palette.text_muted,
            ))
        })
}

/// What the question before uninstalling a plugin, `on` or not, says.
fn uninstall_question(on: bool, palette: &Palette, language: Language) -> Div {
    question_body()
        .child(line(
            text(Key::PluginsUninstallBody, language),
            palette.text_muted,
        ))
        .when(on, |body| {
            body.child(line(
                text(Key::PluginsUninstallStops, language),
                palette.text_muted,
            ))
        })
}

/// A box to tick, `id`, named by `label` beside it. The caller makes it
/// focusable and handles its click.
pub(super) fn tick_box(
    id: &'static str,
    label: &'static str,
    ticked: bool,
    palette: &Palette,
) -> gpui::Stateful<Div> {
    let mark = div()
        .flex_none()
        .size(px(BOX))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius::SM))
        .border_1()
        .border_color(palette.control_border)
        .when(ticked, |mark| {
            mark.bg(palette.shared.accent)
                .text_color(palette.shared.on_accent)
                .child("✓")
        });
    let drawn = div()
        .id(id)
        .role(Role::CheckBox)
        .aria_label(label)
        .aria_toggled(if ticked {
            Toggled::True
        } else {
            Toggled::False
        })
        .flex()
        .items_center()
        .gap(px(spacing::S))
        .cursor_pointer()
        .child(mark)
        .child(label);
    #[cfg(test)]
    let drawn = drawn.debug_selector(move || id.to_owned());
    drawn
}
