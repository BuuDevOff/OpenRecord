//! The rules of Advanced Automation (ADR-0466), on Settings > Automation:
//! the list of rules with what each condition is worth now, the variables,
//! the runs, and the editor of one rule.
//!
//! The view keeps no rule of its own but the one being edited. It draws
//! what [`AutomationService`] holds and is woken by it. A change is made on
//! the background executor, as it is written to the disk; the buttons wait
//! for it.
//!
//! The editor shows what each condition is worth as it is written: the
//! service reads the draft too and runs nothing of it.

mod choices;
mod controls;
mod draft;
mod draw_checks;
mod draw_editor;
mod draw_list;
mod draw_steps;
mod kinds;
#[cfg(test)]
mod tests;
mod words;

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::Arc;

use gpui::{
    div, prelude::*, App, Context, Entity, FocusHandle, Render, Subscription, Task, Window,
};
use openrecord_application::ports::automation::RulesFileError;
use openrecord_application::ports::scenes::CollectionKey;
use openrecord_application::services::automation::{AutomationError, AutomationService};
use openrecord_domain::automation::{limits, Automation, Rule, VariableStart};
use openrecord_domain::ids::RuleId;
use openrecord_domain::scene::SceneCollection;

use crate::components::TextInput;
use crate::locale::{say, Key, Sentence};
use crate::native::file_dialog::{pick_new_path, pick_path, OpenRequest, Picked};
use crate::services::UiServices;
use crate::theme::Appearance;
use crate::tokens::{px, spacing};

/// The name offered for an export.
const EXPORT_NAME: &str = "open-record-rules.json";

/// Runs listed before the user asks for all.
const RUNS_SHOWN: usize = 12;

/// The rule being edited.
#[derive(Debug)]
struct Editing {
    rule: Rule,
    /// It is not in the list yet.
    is_new: bool,
    /// The scene collection its scenes are of now.
    collection: Option<CollectionKey>,
    /// It was of another one.
    moved: bool,
}

/// A text field and what follows its text.
struct Field {
    input: Entity<TextInput>,
    _event: Subscription,
}

/// What the page says of the last change.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Said {
    Done(Sentence),
    Wrong(Sentence),
}

/// The page.
pub struct AutomationView {
    service: Option<Arc<AutomationService>>,
    editing: Option<Editing>,
    /// The rule whose Delete was pressed once.
    deleting: Option<RuleId>,
    fields: HashMap<String, Field>,
    /// The fields whose text cannot be read.
    wrong: BTreeSet<String>,
    focus: HashMap<String, FocusHandle>,
    pending_focus: Option<FocusHandle>,
    visible_focus: Option<FocusHandle>,
    /// The programs with a window, once asked.
    programs: Vec<String>,
    /// A change or a file on its way.
    busy: bool,
    said: Option<Said>,
    all_runs: bool,
    _changes: Task<()>,
}

impl std::fmt::Debug for AutomationView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AutomationView")
            .field("editing", &self.editing.is_some())
            .finish_non_exhaustive()
    }
}

impl AutomationView {
    /// The rules of the [`UiServices`] global.
    pub(crate) fn new(cx: &mut Context<'_, Self>) -> Self {
        let service = cx
            .try_global::<UiServices>()
            .and_then(|services| services.automation.service.clone());
        cx.observe_global::<Appearance>(|_, cx| cx.notify())
            .detach();
        let changes = service.as_ref().map(|service| service.subscribe());
        let changes = cx.spawn(async move |view, cx| {
            let Some(mut changes) = changes else {
                return;
            };
            while changes.changed().await.is_some() {
                if view.update(cx, |_, cx| cx.notify()).is_err() {
                    return;
                }
            }
        });
        Self {
            service,
            editing: None,
            deleting: None,
            fields: HashMap::new(),
            wrong: BTreeSet::new(),
            focus: HashMap::new(),
            pending_focus: None,
            visible_focus: None,
            programs: Vec::new(),
            busy: false,
            said: None,
            all_runs: false,
            _changes: changes,
        }
    }

    /// The page is shown again.
    pub(crate) fn shown(&mut self) {
        self.read_draft(true);
    }

    /// The page is left: the draft stays, but it is no longer read.
    pub(crate) fn leave(&mut self) {
        self.deleting = None;
        self.said = None;
        self.read_draft(false);
    }

    /// Whether a rule is being edited.
    #[cfg(test)]
    fn is_editing(&self) -> bool {
        self.editing.is_some()
    }

    /// Have the service read the condition being edited, or no more.
    fn read_draft(&self, shown: bool) {
        if let Some(service) = &self.service {
            let draft = self.editing.as_ref().filter(|_| shown);
            service.preview(draft.map(|editing| editing.rule.when.clone()));
        }
    }

    /// Parts came or went: every field is named by its place, so they are
    /// made again.
    fn rebuilt(&mut self, cx: &mut Context<'_, Self>) {
        self.fields.clear();
        self.wrong.clear();
        self.edited(cx);
    }

    /// The rule being edited changed.
    fn edited(&mut self, cx: &mut Context<'_, Self>) {
        self.said = None;
        self.read_draft(true);
        cx.notify();
    }

    /// Change the rule being edited; its parts move.
    fn change_rule(&mut self, change: impl FnOnce(&mut Rule), cx: &mut Context<'_, Self>) {
        if let Some(editing) = &mut self.editing {
            change(&mut editing.rule);
            self.rebuilt(cx);
        }
    }

    /// Open the editor on `rule`.
    fn edit_rule(&mut self, rule: Rule, is_new: bool, cx: &mut Context<'_, Self>) {
        let collection = rule.collection.clone().map(CollectionKey::new);
        let own = rule.names_scenes().then_some(collection);
        self.editing = Some(Editing {
            rule,
            is_new,
            collection: own.unwrap_or_else(|| open_collection(cx).0),
            moved: false,
        });
        self.follow_collection(cx);
        self.deleting = None;
        self.rebuilt(cx);
        self.pending_focus = Some(self.handle("rule-back", cx));
        self.ask_programs(cx);
    }

    /// Identifiers belong to a collection: bring the rule being edited to the
    /// one that is open.
    fn follow_collection(&mut self, cx: &mut Context<'_, Self>) {
        let Some(editing) = &mut self.editing else {
            return;
        };
        let (key, scenes) = open_collection(cx);
        if editing.collection != key {
            let raw = key.as_ref().map(CollectionKey::as_str);
            editing.moved |= editing.rule.names_scenes();
            editing.rule.move_to(&scenes, raw);
            editing.collection = key;
            self.rebuilt(cx);
        }
    }

    /// Close the editor; the keyboard goes back to the rule, or to New.
    fn close_editor(&mut self, cx: &mut Context<'_, Self>) {
        let Some(editing) = self.editing.take() else {
            return;
        };
        self.fields.clear();
        self.wrong.clear();
        self.read_draft(false);
        let back = if editing.is_new {
            "rule-new".to_owned()
        } else {
            format!("rule-edit-{}", editing.rule.id.get())
        };
        self.pending_focus = Some(self.handle(&back, cx));
        cx.notify();
    }

    /// Ask which programs have a window, for the lists of the editor.
    fn ask_programs(&mut self, cx: &mut Context<'_, Self>) {
        let Some(service) = &self.service else {
            return;
        };
        let programs = Arc::clone(service.programs());
        cx.spawn(async move |view, cx| {
            let open = cx
                .background_executor()
                .spawn(async move { programs.open_programs() })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.programs = open;
                cx.notify();
            });
        })
        .detach();
    }

    /// Change the rules off the interface's thread, then do `after` and say
    /// `done`.
    fn change(
        &mut self,
        change: impl FnOnce(&mut Automation) + Send + 'static,
        done: Option<Sentence>,
        after: impl FnOnce(&mut Self, &mut Context<'_, Self>) + 'static,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(service) = self.service.clone().filter(|_| !self.busy) else {
            return;
        };
        self.busy = true;
        self.deleting = None;
        cx.spawn(async move |view, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { service.edit(change) })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.busy = false;
                view.said = match result {
                    Ok(()) => {
                        after(view, cx);
                        done.map(Said::Done)
                    }
                    Err(error) => Some(Said::Wrong(refused(&error))),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Keep the rule being edited.
    fn save_rule(&mut self, cx: &mut Context<'_, Self>) {
        self.follow_collection(cx);
        let Some(editing) = &self.editing else {
            return;
        };
        if self.wrong.is_empty() && editing.rule.check().is_ok() {
            let mut rule = editing.rule.clone();
            editing.rule.name.trim().clone_into(&mut rule.name);
            editing.rule.group.trim().clone_into(&mut rule.group);
            rule.collection = rule
                .names_scenes()
                .then(|| editing.collection.clone())
                .flatten()
                .map(|key| key.as_str().to_owned());
            let is_new = editing.is_new;
            let done = Sentence::new(Key::AutomationSaved).with("name", rule.name.clone());
            self.change(
                move |rules| {
                    if is_new {
                        rule.id = rules.new_id();
                    }
                    rules.put(rule);
                },
                Some(done),
                Self::close_editor,
                cx,
            );
        }
    }

    /// Start a new rule.
    fn new_rule(&mut self, cx: &mut Context<'_, Self>) {
        let mut rule = Rule::new(RuleId::from_raw(0), say(Key::AutomationNewName));
        rule.enabled = true;
        self.edit_rule(rule, true, cx);
    }

    /// Keep the variable typed in the two fields.
    fn add_variable(&mut self, cx: &mut Context<'_, Self>) {
        let typed = |id: &str| {
            let field = self.fields.get(id);
            field.map_or_else(String::new, |field| {
                field.input.read(cx).text().trim().to_owned()
            })
        };
        let (name, value) = (typed("variable-name"), typed("variable-value"));
        if name.is_empty() || name.chars().count() > limits::NAME {
            self.said = Some(Said::Wrong(Sentence::new(Key::AutomationWrongVariable)));
            cx.notify();
            return;
        }
        self.change(
            move |rules| match rules.variables.iter_mut().find(|v| v.name == name) {
                Some(held) => held.value = value,
                None => rules.variables.push(VariableStart { name, value }),
            },
            None,
            |view, _| {
                view.fields.remove("variable-name");
                view.fields.remove("variable-value");
            },
            cx,
        );
    }

    /// Write every rule in a file the user names.
    fn export(&mut self, cx: &mut Context<'_, Self>) {
        let Some(rules) = self.service.as_ref().map(|service| service.rules()) else {
            return;
        };
        let files = Arc::clone(&cx.global::<UiServices>().automation.files);
        let picked = pick_new_path(Path::new(""), Some(EXPORT_NAME), cx);
        self.busy = true;
        cx.spawn(async move |view, cx| {
            let said = match picked.await {
                Picked::Chosen(to) => {
                    let write = async move { files.write(&to, &rules) };
                    Some(match cx.background_executor().spawn(write).await {
                        Ok(()) => Said::Done(Sentence::new(Key::AutomationExported)),
                        Err(error) => file_refused(error),
                    })
                }
                Picked::Cancelled => None,
                Picked::Failed => Some(Said::Wrong(Sentence::new(Key::AutomationNoDialog))),
            };
            let _ = view.update(cx, |view, cx| {
                view.busy = false;
                view.said = said;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Add the rules of a file the user picks, each off.
    fn import(&mut self, cx: &mut Context<'_, Self>) {
        if self.service.is_none() {
            return;
        }
        let services = cx.global::<UiServices>();
        let files = Arc::clone(&services.automation.files);
        let (key, scenes) = services.scenes.service.keyed_snapshot();
        let picked = pick_path(OpenRequest::file(say(Key::AutomationImport)), cx);
        self.busy = true;
        cx.spawn(async move |view, cx| {
            let read = match picked.await {
                Picked::Chosen(from) => {
                    let read = async move { files.read(&from) };
                    Ok(cx.background_executor().spawn(read).await)
                }
                Picked::Cancelled => Err(None),
                Picked::Failed => Err(Some(Sentence::new(Key::AutomationNoDialog))),
            };
            let _ = view.update(cx, |view, cx| {
                view.busy = false;
                match read {
                    Ok(Ok(other)) => {
                        let count = other.rules.len();
                        let key = key.map(|key| key.as_str().to_owned());
                        let fits = view.service.as_ref().is_some_and(|service| {
                            let mut rules = Automation::clone(&service.rules());
                            rules.import(&other, &scenes, key.as_deref()).is_some()
                        });
                        if !fits {
                            let many = Sentence::new(Key::AutomationTooMany);
                            view.said = Some(Said::Wrong(many));
                            cx.notify();
                            return;
                        }
                        let done =
                            Sentence::new(Key::AutomationImported).with("count", count.to_string());
                        view.change(
                            move |rules| {
                                rules.import(&other, &scenes, key.as_deref());
                            },
                            Some(done),
                            |_, _| {},
                            cx,
                        );
                    }
                    Ok(Err(error)) => view.said = Some(file_refused(error)),
                    Err(why) => view.said = why.map(Said::Wrong),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

/// The open scene collection and its key.
fn open_collection(cx: &App) -> (Option<CollectionKey>, Arc<SceneCollection>) {
    cx.global::<UiServices>().scenes.service.keyed_snapshot()
}

/// Why the rules were not changed.
fn refused(error: &AutomationError) -> Sentence {
    match error {
        AutomationError::Invalid => Sentence::new(Key::AutomationInvalid),
        AutomationError::NotSaved(error) => {
            Sentence::new(Key::AutomationNotSaved).with_reason("why", error.to_string())
        }
    }
}

fn file_refused(error: RulesFileError) -> Said {
    Said::Wrong(Sentence::new(words::file_problem(error)))
}

impl Render for AutomationView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        if let Some(focus) = self.pending_focus.take() {
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        self.visible_focus = window
            .last_input_was_keyboard()
            .then(|| window.focused(cx))
            .flatten();
        self.follow_collection(cx);
        let palette = cx.global::<Appearance>().settings.palette();
        let page = div().w_full().flex().flex_col().gap(px(spacing::M));
        let Some(service) = self.service.clone() else {
            return page.child(crate::views::settings::page_note(
                say(Key::AutomationNone),
                &palette,
            ));
        };
        if self.editing.is_some() {
            page.children(self.editor(&service, &palette, cx))
        } else {
            page.children(self.list(&service, &palette, cx))
        }
    }
}
