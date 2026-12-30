//! Installing, updating, going back and uninstalling from the Plugins page
//! (`TASK.md` 12.4, ADR-0290): what is under way, the question asked, how
//! the last one ended, and the calls to the catalog. The panels are drawn
//! by `manage_panels.rs`.
//!
//! Install from a file and a row's Update from a file open the system's
//! file dialog; the package picked is checked where it is, with nothing
//! written, and shown before the user allows it. Going back and
//! uninstalling ask first too. Every call runs on the background
//! executor, one at a time, then the list is read again. Paths are never
//! logged or shown. Asking the registry for its list, or for the package of
//! an update, runs the same way (`news.rs`, ADR-0346).

use std::path::PathBuf;
use std::sync::Arc;

use gpui::Context;
use openrecord_application::ports::plugin_host::{InstalledPlugin, PluginHostError};
use openrecord_application::services::plugin_catalog::{
    is_on, PlanError, PlannedInstall, PluginCatalog,
};
use openrecord_domain::plugin::{ConsentPrompt, PluginId, PluginVersion};

use super::manage_panels::{
    CANCEL_FOCUS, CHECK_FOCUS, INSTALL_FOCUS, ROLL_BACK_FOCUS, UNINSTALL_FOCUS, UPDATE_FOCUS,
};
use super::news::{NEWS_CHECK_FOCUS, NEWS_UPDATE_FOCUS};
use super::{catalog, PluginsPage, TURN_FOCUS};
use crate::locale::{self, fill, text, Key, Language};
use crate::native::file_dialog::{pick_path, OpenRequest, Picked};
use crate::native::plugin_watch::why_text;
use crate::views::settings::SettingsView;

/// The row an action started from: its place in the list and its plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Row {
    /// Its place in the list, which names its focus handles.
    pub(super) index: u64,
    /// The plugin.
    pub(super) id: PluginId,
    /// The plugin's name.
    pub(super) name: String,
    /// Whether the action started from the registry's news of the plugin
    /// (`news.rs`), where its question is then asked.
    pub(super) news: bool,
}

impl Row {
    /// The row of `plugin`, the `index`th of the list.
    pub(super) fn of(index: u64, plugin: &InstalledPlugin) -> Self {
        Self {
            index,
            id: plugin.manifest.id.clone(),
            name: plugin.manifest.name.clone(),
            news: false,
        }
    }

    /// The row of the installed plugin `id`, the `index`th of the list,
    /// whose files cannot be read: its identifier is all it is known by.
    pub(super) fn unreadable(index: u64, id: &PluginId) -> Self {
        Self {
            index,
            id: id.clone(),
            name: id.to_string(),
            news: false,
        }
    }
}

/// What is under way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Task {
    /// The system's file dialog is open.
    Picking,
    /// A package is being checked, picked from a row or from the panel.
    Checking(Option<Row>),
    /// A package is being installed.
    Installing(Option<Row>),
    /// A plugin is going back to its earlier version.
    RollingBack(PluginId),
    /// A plugin is being uninstalled.
    Uninstalling(PluginId),
    /// The registry's list is being read.
    Refreshing,
    /// The update of a plugin is being downloaded.
    Downloading(Row),
}

/// What the page asks before it changes what is installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Question {
    /// Install the package shown.
    Install {
        /// What was found, and what installing it does.
        plan: Box<PlannedInstall>,
        /// The row whose Update picked it.
        row: Option<Row>,
        /// Whether the box is ticked.
        ticked: bool,
    },
    /// Go back to the earlier version of the plugin.
    RollBack {
        /// The plugin, as listed.
        plugin: Box<InstalledPlugin>,
        /// Its row.
        row: Row,
        /// The version it goes back to.
        to: PluginVersion,
    },
    /// Uninstall the plugin.
    Uninstall {
        /// Its row.
        row: Row,
        /// Whether the plugin is on: it is stopped first.
        on: bool,
        /// Whether its data goes too.
        delete_data: bool,
    },
}

impl Question {
    /// The row the question is asked in; `None` for the install panel.
    pub(super) const fn row(&self) -> Option<&Row> {
        match self {
            Self::Install { row, .. } => row.as_ref(),
            Self::RollBack { row, .. } | Self::Uninstall { row, .. } => Some(row),
        }
    }

    /// The focus name of the button that asked it.
    const fn asked_by(&self) -> &'static str {
        match self {
            Self::Install { row: None, .. } => INSTALL_FOCUS,
            Self::Install { row: Some(row), .. } if row.news => NEWS_UPDATE_FOCUS,
            Self::Install { row: Some(_), .. } => UPDATE_FOCUS,
            Self::RollBack { .. } => ROLL_BACK_FOCUS,
            Self::Uninstall { .. } => UNINSTALL_FOCUS,
        }
    }
}

/// How the last action ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Outcome {
    /// Installed; `on` when it was on before and starts again.
    Installed {
        name: String,
        version: PluginVersion,
        on: bool,
    },
    /// Back to its earlier version.
    RolledBack {
        name: String,
        version: PluginVersion,
    },
    /// Back to its earlier version, and off for want of a permission.
    RolledBackOff { name: String },
    /// Uninstalled, with its data or not.
    Uninstalled { name: String, data: bool },
    /// The package picked was refused: nothing was installed.
    NotInstalled(PluginHostError),
    /// The package picked in the row of `name` is the plugin `other`.
    OtherPlugin { name: String, other: String },
    /// The file dialog did not open.
    NoDialog,
    /// It could not go back.
    NotRolledBack {
        name: String,
        error: PluginHostError,
    },
    /// It was not removed, or not entirely.
    NotUninstalled {
        name: String,
        error: PluginHostError,
    },
}

impl Outcome {
    /// Whether the action did not do all it was asked.
    pub(super) const fn is_failure(&self) -> bool {
        match self {
            Self::Installed { .. } | Self::RolledBack { .. } | Self::Uninstalled { .. } => false,
            Self::RolledBackOff { .. }
            | Self::NotInstalled(_)
            | Self::OtherPlugin { .. }
            | Self::NoDialog
            | Self::NotRolledBack { .. }
            | Self::NotUninstalled { .. } => true,
        }
    }

    /// The outcome in `language`: one sentence or two.
    pub(super) fn said(&self, language: Language) -> String {
        let with = |key, name: &str, version: &PluginVersion| {
            let version = version.to_string();
            fill(key, language, &[("name", name), ("version", &version)])
        };
        match self {
            Self::Installed { name, version, on } => with(
                if *on {
                    Key::PluginsDoneInstalledOn
                } else {
                    Key::PluginsDoneInstalled
                },
                name,
                version,
            ),
            Self::RolledBack { name, version } => with(Key::PluginsDoneRolledBack, name, version),
            Self::RolledBackOff { name } => {
                fill(Key::PluginsRolledBackOff, language, &[("name", name)])
            }
            Self::Uninstalled { name, data } => fill(
                if *data {
                    Key::PluginsDoneUninstalledData
                } else {
                    Key::PluginsDoneUninstalled
                },
                language,
                &[("name", name)],
            ),
            Self::NotInstalled(error) => fill(
                Key::PluginsNotInstalled,
                language,
                &[("reason", package_why_text(*error, language))],
            ),
            Self::OtherPlugin { name, other } => fill(
                Key::PluginsNotInstalledOther,
                language,
                &[("name", name), ("other", other)],
            ),
            Self::NoDialog => text(Key::PluginsInstallNoDialog, language).to_owned(),
            Self::NotRolledBack { name, error } => fill(
                Key::PluginsNotRolledBack,
                language,
                &[("name", name), ("reason", why_text(*error, language))],
            ),
            Self::NotUninstalled { name, error } => fill(
                Key::PluginsNotUninstalled,
                language,
                &[("name", name), ("reason", why_text(*error, language))],
            ),
        }
    }
}

/// Why a package picked to be installed was refused, in `language`: the
/// words of [`why_text`], but for the reasons that read otherwise of a
/// package than of an installed plugin.
pub(super) fn package_why_text(error: PluginHostError, language: Language) -> &'static str {
    let key = match error {
        PluginHostError::Untrusted => Key::PluginsWhyPackageUntrusted,
        PluginHostError::Damaged => Key::PluginsWhyPackageDamaged,
        PluginHostError::Invalid => Key::PluginsWhyPackageInvalid,
        PluginHostError::Unsigned
        | PluginHostError::Revoked
        | PluginHostError::NewerFormat
        | PluginHostError::Incompatible
        | PluginHostError::WrongSystem
        | PluginHostError::NotGranted
        | PluginHostError::NotInstalled
        | PluginHostError::Storage
        | PluginHostError::NoScriptHost => return why_text(error, language),
    };
    text(key, language)
}

/// What the page holds of these actions between frames.
#[derive(Debug, Default)]
pub(super) struct Manage {
    /// What is under way, if anything.
    pub(super) task: Option<Task>,
    /// The question asked, if any.
    pub(super) question: Option<Question>,
    /// How the last action ended, and whether it started from a row.
    pub(super) outcome: Option<(bool, Outcome)>,
}

impl PluginsPage {
    /// Whether the catalog is working on something the page asked for:
    /// nothing else starts until it is done.
    pub(super) const fn occupied(&self) -> bool {
        self.busy.is_some() || self.manage.task.is_some()
    }

    /// Forget every question and the last outcome, as another action
    /// starts.
    pub(super) fn clear_questions(&mut self) {
        self.asking = None;
        self.refused = None;
        self.news.failed = None;
        self.manage.question = None;
        self.manage.outcome = None;
    }
}

/// The permission prompt of a package shown: every permission it asks
/// for, since installing it grants all of them.
pub(super) fn prompt_of(plan: &PlannedInstall) -> ConsentPrompt {
    ConsentPrompt::new(&plan.shown.manifest, &plan.shown.manifest.capabilities)
}

/// Whether the user must tick the box before installing `plan`: for what the
/// permission prompt says, or because nobody vouches for it (ADR-0448).
pub(super) fn needs_check_box(plan: &PlannedInstall) -> bool {
    prompt_of(plan).needs_check_box || !plan.shown.signature.is_vouched()
}

/// Whether the question's confirm button may be pressed.
pub(super) fn may_confirm(question: &Question) -> bool {
    match question {
        Question::Install { plan, ticked, .. } => *ticked || !needs_check_box(plan),
        Question::RollBack { .. } | Question::Uninstall { .. } => true,
    }
}

impl SettingsView {
    /// Open the system's file dialog for a package, from `row`'s Update or
    /// from the install panel, then check what was picked.
    pub(super) fn pick_plugin(&mut self, row: Option<Row>, cx: &mut Context<'_, Self>) {
        if catalog(cx).is_none() || self.plugins.occupied() {
            return;
        }
        self.plugins.clear_questions();
        self.plugins.manage.task = Some(Task::Picking);
        cx.notify();
        let prompt = text(Key::PluginsInstallPick, locale::language(cx));
        let answer = pick_path(OpenRequest::file(prompt), cx);
        cx.spawn(async move |this, cx| {
            let picked = answer.await;
            this.update(cx, |view, cx| {
                view.plugins.manage.task = None;
                match picked {
                    Picked::Chosen(package) => view.check_package(package, row, cx),
                    Picked::Cancelled => {}
                    Picked::Failed => {
                        view.plugins.manage.outcome = Some((row.is_some(), Outcome::NoDialog));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Check the package in `package`, downloaded from the registry the
    /// Marketplace browses (ADR-0320), then ask about it as about one
    /// picked from the disk.
    pub(in crate::views) fn review_plugin(&mut self, package: PathBuf, cx: &mut Context<'_, Self>) {
        self.check_package(package, None, cx);
    }

    /// Check `package` where it is, writing nothing, then ask about it or
    /// say why it is refused.
    pub(super) fn check_package(
        &mut self,
        package: PathBuf,
        row: Option<Row>,
        cx: &mut Context<'_, Self>,
    ) {
        let only = row.as_ref().map(|row| row.id.clone());
        self.manage_plugin(
            Task::Checking(row.clone()),
            move |catalog| catalog.plan_install(&package, only.as_ref()),
            move |view, planned, cx| match planned {
                Ok(plan) => view.ask(
                    Question::Install {
                        plan: Box::new(plan),
                        row,
                        ticked: false,
                    },
                    cx,
                ),
                Err(error) => {
                    let from_row = row.is_some();
                    let outcome = match error {
                        PlanError::Host(error) => Outcome::NotInstalled(error),
                        PlanError::OtherPlugin { name } => Outcome::OtherPlugin {
                            name: row.map_or_else(String::new, |row| row.name),
                            other: name,
                        },
                    };
                    view.plugins.manage.outcome = Some((from_row, outcome));
                }
            },
            cx,
        );
    }

    /// Ask `question`, and take the focus to its first control: the box
    /// that must be ticked, or Cancel.
    pub(super) fn ask(&mut self, question: Question, cx: &mut Context<'_, Self>) {
        if self.plugins.occupied() {
            return;
        }
        let first = if may_confirm(&question) {
            CANCEL_FOCUS
        } else {
            CHECK_FOCUS
        };
        self.plugins.clear_questions();
        self.plugins.manage.question = Some(question);
        self.pending_focus = Some(self.focus.get(first, 0, cx));
        cx.notify();
    }

    /// Close the question, change nothing, and give the focus back to the
    /// button that asked it.
    pub(super) fn dismiss_question(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(question) = self.plugins.manage.question.take() {
            let index = question.row().map_or(0, |row| row.index);
            self.pending_focus = Some(self.focus.get(question.asked_by(), index, cx));
        }
        cx.notify();
    }

    /// Tick or clear the box of the question.
    pub(super) fn tick_question(&mut self, cx: &mut Context<'_, Self>) {
        match &mut self.plugins.manage.question {
            Some(Question::Install { ticked, .. }) => *ticked = !*ticked,
            Some(Question::Uninstall { delete_data, .. }) => *delete_data = !*delete_data,
            Some(Question::RollBack { .. }) | None => return,
        }
        cx.notify();
    }

    /// Do what the question asks, if its box is ticked when it must be.
    pub(super) fn confirm_question(&mut self, cx: &mut Context<'_, Self>) {
        if self.plugins.occupied() {
            return;
        }
        let Some(question) = self
            .plugins
            .manage
            .question
            .take_if(|asked| may_confirm(asked))
        else {
            return;
        };
        // The confirm button goes with the question, and the button that
        // asked it may go with the version or the plugin: the focus moves
        // to one that stays.
        let (name, index) = match &question {
            Question::Install { row: Some(row), .. } if row.news => (NEWS_CHECK_FOCUS, 0),
            Question::Install { row, .. } => {
                (question.asked_by(), row.as_ref().map_or(0, |row| row.index))
            }
            Question::RollBack { row, .. } => (TURN_FOCUS, row.index),
            Question::Uninstall { .. } => (INSTALL_FOCUS, 0),
        };
        self.pending_focus = Some(self.focus.get(name, index, cx));
        match question {
            Question::Install {
                mut plan,
                row,
                ticked,
            } => {
                // The box said that nobody vouches for it.
                plan.accepted = ticked;
                self.install_plugin(plan, row, cx);
            }
            Question::RollBack { row, .. } => self.roll_plugin_back(row, cx),
            Question::Uninstall {
                row, delete_data, ..
            } => self.uninstall_plugin(row, delete_data, cx),
        }
    }

    fn install_plugin(
        &mut self,
        plan: Box<PlannedInstall>,
        row: Option<Row>,
        cx: &mut Context<'_, Self>,
    ) {
        let from_row = row.is_some();
        self.manage_plugin(
            Task::Installing(row),
            move |catalog| catalog.install_planned(&plan),
            move |view, installed, _| {
                let outcome = match installed {
                    Ok(plugin) => Outcome::Installed {
                        on: is_on(plugin.status),
                        version: plugin.manifest.version,
                        name: plugin.manifest.name,
                    },
                    Err(error) => Outcome::NotInstalled(error),
                };
                view.plugins.manage.outcome = Some((from_row, outcome));
            },
            cx,
        );
    }

    fn roll_plugin_back(&mut self, row: Row, cx: &mut Context<'_, Self>) {
        let Row { id, name, .. } = row;
        self.manage_plugin(
            Task::RollingBack(id.clone()),
            move |catalog| catalog.roll_back(&id),
            move |view, back, _| {
                let outcome = match back {
                    Ok(plugin) => Outcome::RolledBack {
                        name,
                        version: plugin.manifest.version,
                    },
                    // The one refusal that comes after the switch
                    // (`PluginCatalog::roll_back`).
                    Err(PluginHostError::NotGranted) => Outcome::RolledBackOff { name },
                    Err(error) => Outcome::NotRolledBack { name, error },
                };
                view.plugins.manage.outcome = Some((true, outcome));
            },
            cx,
        );
    }

    fn uninstall_plugin(&mut self, row: Row, delete_data: bool, cx: &mut Context<'_, Self>) {
        let Row { id, name, .. } = row;
        self.manage_plugin(
            Task::Uninstalling(id.clone()),
            move |catalog| catalog.uninstall(&id, delete_data),
            move |view, removed, _| {
                let outcome = match removed {
                    Ok(()) => Outcome::Uninstalled {
                        name,
                        data: delete_data,
                    },
                    Err(error) => Outcome::NotUninstalled { name, error },
                };
                view.plugins.manage.outcome = Some((true, outcome));
            },
            cx,
        );
    }

    /// Run `work` on the background executor as `task`, then `done` with
    /// what it gave, then read the list again.
    pub(super) fn manage_plugin<T: Send + 'static>(
        &mut self,
        task: Task,
        work: impl FnOnce(&PluginCatalog) -> T + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Context<'_, Self>) + 'static,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(catalog) = catalog(cx) else {
            return;
        };
        if self.plugins.occupied() {
            return;
        }
        self.plugins.clear_questions();
        self.plugins.manage.task = Some(task);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let catalog = Arc::clone(&catalog);
            let result = cx
                .background_executor()
                .spawn(async move { work(&catalog) })
                .await;
            this.update(cx, |view, cx| {
                view.plugins.manage.task = None;
                done(view, result, cx);
                view.read_plugins(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
