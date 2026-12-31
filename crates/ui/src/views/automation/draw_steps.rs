//! The steps of the rule being edited, THEN and ELSE.

use std::rc::Rc;

use gpui::{div, prelude::*, AnyElement, Context, Div, Role, SharedString};
use openrecord_domain::automation::{
    limits, Action, Branch, Command, FilterRef, ItemRef, Rule, SceneRef, SoundRef, Switch,
    VariableChange,
};
use openrecord_domain::studio::{CanvasTarget, StudioCanvas};

use super::choices::{Choices, Named};
use super::controls::{line, word};
use super::draft::{move_step, parse_seconds, seconds_text, steps_mut};
use super::draw_checks::{place_of, said, with_chosen, NAME, NUMBER};
use super::kinds::StepKind;
use super::{words, AutomationView};
use crate::components::{ButtonKind, IconName};
use crate::locale::{say, say_with, Key};
use crate::theme::Palette;
use crate::tokens::{px, spacing};

/// Where a step is.
#[derive(Debug, Clone, Copy)]
struct At {
    branch: Branch,
    place: usize,
}

impl At {
    fn id(self) -> String {
        format!("{}-{}", branch_id(self.branch), self.place)
    }
}

const fn branch_id(branch: Branch) -> &'static str {
    match branch {
        Branch::Then => "then",
        Branch::Else => "else",
    }
}

/// The name of a control of the step `at`.
fn named(part: Key, at: At) -> String {
    let place = (at.place + 1).to_string();
    say_with(
        Key::AutomationStepPart,
        &[
            ("part", say(part)),
            ("place", &place),
            ("branch", say(words::branch(at.branch))),
        ],
    )
}

const SWITCHES: [Switch; 3] = [Switch::On, Switch::Off, Switch::Toggle];
const CANVASES: [CanvasTarget; 3] = [
    CanvasTarget::Both,
    CanvasTarget::One(StudioCanvas::Pc),
    CanvasTarget::One(StudioCanvas::Mobile),
];

impl AutomationView {
    /// Change the step `at`, leaving its fields as they are.
    fn set_step(&mut self, at: At, change: impl FnOnce(&mut Action), cx: &mut Context<'_, Self>) {
        if let Some(editing) = &mut self.editing {
            if let Some(step) = steps_mut(&mut editing.rule, at.branch).get_mut(at.place) {
                change(step);
            }
            self.edited(cx);
        }
    }

    /// The steps of `branch`, then the button that adds one.
    pub(super) fn steps(
        &mut self,
        steps: &[Action],
        branch: Branch,
        choices: &Choices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let rows: Vec<AnyElement> = steps
            .iter()
            .enumerate()
            .map(|(place, step)| {
                self.step(
                    step,
                    At { branch, place },
                    steps.len(),
                    choices,
                    palette,
                    cx,
                )
            })
            .collect();
        let first = StepKind::ALL.iter().find_map(|kind| kind.start(choices));
        let place = steps.len();
        let more = first.filter(|_| place < limits::STEPS).map(|first| {
            let name = say_with(
                Key::AutomationAddStepName,
                &[("branch", say(words::branch(branch)))],
            );
            self.button(
                &format!("{}-add", branch_id(branch)),
                (say(Key::AutomationAddStep), name),
                ButtonKind::Secondary,
                palette,
                cx,
                move |view, cx| {
                    let first = first.clone();
                    view.change_rule(|rule| steps_mut(rule, branch).push(first), cx);
                    let id = format!("{}-kind", At { branch, place }.id());
                    view.pending_focus = Some(view.handle(&id, cx));
                },
            )
        });
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .child(
                div()
                    .id(branch_id(branch))
                    .role(Role::List)
                    .aria_label(say(words::branch(branch)))
                    .flex()
                    .flex_col()
                    .gap(px(spacing::S))
                    .children(rows),
            )
            .child(line().children(more))
    }

    /// One step: its kind, what it needs, its place and its end.
    fn step(
        &mut self,
        step: &Action,
        at: At,
        count: usize,
        choices: &Choices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let id = at.id();
        let kind = self.step_kind(step, at, choices, palette, cx);
        let parts = self.step_parts(step, at, choices, palette, cx);
        let mut ends: Vec<AnyElement> = Vec::new();
        for (down, part, there) in [
            (false, Key::AutomationUp, at.place > 0),
            (true, Key::AutomationDown, at.place + 1 < count),
        ] {
            if there {
                ends.push(self.move_button(at, down, part, palette, cx));
            }
        }
        ends.push(self.icon_button(
            &format!("{id}-remove"),
            IconName::Close,
            named(Key::AutomationRemove, at),
            palette,
            cx,
            move |view, cx| {
                let take_out = |rule: &mut Rule| {
                    let steps = steps_mut(rule, at.branch);
                    if at.place < steps.len() {
                        steps.remove(at.place);
                    }
                };
                view.change_rule(take_out, cx);
                let add = format!("{}-add", branch_id(at.branch));
                view.pending_focus = Some(view.handle(&add, cx));
            },
        ));
        div()
            .id(SharedString::from(id))
            .role(Role::ListItem)
            .aria_label(named(StepKind::of(step).label(), at))
            .child(
                line()
                    .child(word(format!("{}.", at.place + 1), palette))
                    .child(kind)
                    .children(parts)
                    .child(div().flex_1())
                    .children(ends),
            )
            .into_any_element()
    }

    fn move_button(
        &mut self,
        at: At,
        down: bool,
        part: Key,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let way = if down { "down" } else { "up" };
        self.button(
            &format!("{}-{way}", at.id()),
            (say(part), named(part, at)),
            ButtonKind::Quiet,
            palette,
            cx,
            move |view, cx| {
                let mut moved = false;
                view.change_rule(
                    |rule| moved = move_step(steps_mut(rule, at.branch), at.place, down),
                    cx,
                );
                if moved {
                    // The keyboard goes with the step, to a control it has
                    // wherever it is.
                    let place = if down { at.place + 1 } else { at.place - 1 };
                    let id = format!("{}-kind", At { place, ..at }.id());
                    view.pending_focus = Some(view.handle(&id, cx));
                }
            },
        )
    }

    /// The drop-down of the kind of the step `at`: the kinds the project has
    /// something for, and its own.
    fn step_kind(
        &mut self,
        step: &Action,
        at: At,
        choices: &Choices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let own = StepKind::of(step);
        let offered: Vec<(StepKind, Option<Action>)> = StepKind::ALL
            .into_iter()
            .map(|kind| (kind, kind.start(choices)))
            .filter(|(kind, start)| start.is_some() || *kind == own)
            .collect();
        let labels: Vec<Key> = offered.iter().map(|(kind, _)| kind.label()).collect();
        let chosen = offered.iter().position(|(kind, _)| *kind == own);
        self.select(
            &format!("{}-kind", at.id()),
            named(Key::AutomationKind, at),
            &said(&labels),
            chosen.unwrap_or(0),
            palette,
            cx,
            move |view, place, cx| {
                let start = offered.get(place).and_then(|(_, start)| start.clone());
                if let Some(action) = start {
                    let put = |rule: &mut Rule| {
                        if let Some(step) = steps_mut(rule, at.branch).get_mut(at.place) {
                            *step = action;
                        }
                    };
                    view.change_rule(put, cx);
                }
            },
        )
    }

    /// A drop-down of the step `at`.
    fn step_choice(
        &mut self,
        (at, part): (At, Key),
        options: &[SharedString],
        chosen: usize,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
        put: impl Fn(&mut Action, usize) + 'static,
    ) -> AnyElement {
        self.select(
            &format!("{}-{}", at.id(), part as usize),
            named(part, at),
            options,
            chosen,
            palette,
            cx,
            move |view, place, cx| view.set_step(at, |step| put(step, place), cx),
        )
    }

    /// A drop-down of the step `at` over `all`, of the project, which says
    /// when `chosen` is gone.
    fn step_named<T: Clone + 'static>(
        &mut self,
        (at, part): (At, Key),
        all: &[Named<T>],
        chosen: (impl Fn(&T) -> bool, &str),
        palette: &Palette,
        cx: &mut Context<'_, Self>,
        put: impl Fn(&mut Action, &T) + 'static,
    ) -> AnyElement {
        let (options, place, gone) = with_chosen(all, chosen.0, chosen.1);
        let values: Vec<T> = all.iter().map(|one| one.value.clone()).collect();
        self.step_choice(
            (at, part),
            &options,
            place,
            palette,
            cx,
            move |step, place| {
                if let Some(value) = values.get(place.saturating_sub(usize::from(gone))) {
                    put(step, value);
                }
            },
        )
    }

    /// On, off or the other way, in the words `keys`.
    fn step_switch(
        &mut self,
        at: At,
        keys: [Key; 3],
        to: Switch,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        self.step_choice(
            (at, Key::AutomationChange),
            &said(&keys),
            place_of(&SWITCHES, &to),
            palette,
            cx,
            |step, place| {
                if let Action::Do(
                    Command::ShowItem { to, .. }
                    | Command::SwitchFilter { to, .. }
                    | Command::Mute { to, .. },
                ) = step
                {
                    *to = SWITCHES[place.min(SWITCHES.len() - 1)];
                }
            },
        )
    }

    /// A text of the step `at`.
    fn step_text(
        &mut self,
        (at, part): (At, Key),
        text: &str,
        width: f32,
        cx: &mut Context<'_, Self>,
        put: impl Fn(&mut Action, &str) -> bool + 'static,
    ) -> AnyElement {
        self.field(
            &format!("{}-{}", at.id(), part as usize),
            move || named(part, at),
            text,
            width,
            cx,
            Rc::new(move |rule, text| {
                let step = steps_mut(rule, at.branch).get_mut(at.place);
                step.is_some_and(|step| put(step, text))
            }),
        )
        .into_any_element()
    }

    /// The controls of what the step `at` does.
    fn step_parts(
        &mut self,
        step: &Action,
        at: At,
        choices: &Choices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let command = match step {
            Action::Do(command) => command,
            Action::RunRule(rule) => {
                return vec![self.step_named(
                    (at, Key::AutomationRule),
                    &choices.rules,
                    (|held| held == rule, ""),
                    palette,
                    cx,
                    |step, chosen| *step = Action::RunRule(*chosen),
                )];
            }
            Action::SetVariable { name, change } => {
                return self.variable_parts(name, change, at, choices, palette, cx);
            }
            Action::Wait { ms } => return self.wait_parts(*ms, at, palette, cx),
        };
        match command {
            Command::PickScene { canvases, scene } => {
                self.pick_parts((scene, *canvases), at, choices, palette, cx)
            }
            Command::ShowItem { item, to } => {
                self.show_parts((item, *to), at, choices, palette, cx)
            }
            Command::SwitchFilter { filter, to } => {
                let chosen = self.filter_choice(filter, at, choices, palette, cx);
                let on_off = [
                    Key::AutomationTurnOn,
                    Key::AutomationTurnOff,
                    Key::AutomationToggle,
                ];
                vec![chosen, self.step_switch(at, on_off, *to, palette, cx)]
            }
            Command::SetFilter { filter, .. } => {
                self.settings_parts(filter, at, choices, palette, cx)
            }
            Command::SetVolume { sound, db } => {
                self.volume_parts((sound, *db), at, choices, palette, cx)
            }
            Command::Mute { sound, to } => vec![
                self.sound_choice(sound, at, choices, palette, cx),
                self.step_switch(
                    at,
                    [
                        Key::AutomationMute,
                        Key::AutomationUnmute,
                        Key::AutomationToggle,
                    ],
                    *to,
                    palette,
                    cx,
                ),
            ],
            Command::Animate { animation } => {
                self.animation_parts(animation, at, choices, palette, cx)
            }
            Command::SaveClip { length } => self.clip_parts(*length, at, choices, palette, cx),
            Command::StartRecording | Command::StopRecording => Vec::new(),
        }
    }

    /// How long to wait.
    fn wait_parts(
        &mut self,
        ms: u32,
        at: At,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let seconds = self.step_text(
            (at, Key::AutomationWaitFor),
            &seconds_text(ms),
            NUMBER,
            cx,
            |step, text| {
                let read = parse_seconds(text).filter(|ms| *ms <= limits::LONGEST_MS);
                if let (Action::Wait { ms }, Some(read)) = (step, read) {
                    *ms = read;
                }
                read.is_some()
            },
        );
        let unit = word(say(Key::AutomationSeconds), palette);
        vec![seconds, unit.into_any_element()]
    }

    /// The scene and its canvases.
    fn pick_parts(
        &mut self,
        (scene, canvases): (&SceneRef, CanvasTarget),
        at: At,
        choices: &Choices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        vec![
            self.step_named(
                (at, Key::AutomationScene),
                &choices.scenes,
                (|held| held.id == scene.id, &scene.name),
                palette,
                cx,
                |step, chosen| {
                    if let Action::Do(Command::PickScene { scene, .. }) = step {
                        *scene = chosen.clone();
                    }
                },
            ),
            self.step_choice(
                (at, Key::AutomationCanvas),
                &said(&[
                    Key::AutomationBoth,
                    Key::AutomationPc,
                    Key::AutomationMobile,
                ]),
                place_of(&CANVASES, &canvases),
                palette,
                cx,
                |step, place| {
                    if let Action::Do(Command::PickScene { canvases, .. }) = step {
                        *canvases = CANVASES[place.min(CANVASES.len() - 1)];
                    }
                },
            ),
        ]
    }

    /// The source, and shown or hidden.
    fn show_parts(
        &mut self,
        (item, to): (&ItemRef, Switch),
        at: At,
        choices: &Choices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let name = format!("{} › {}", item.scene.name, item.name);
        vec![
            self.step_named(
                (at, Key::AutomationItem),
                &choices.items,
                (
                    |held| held.id == item.id && held.scene.id == item.scene.id,
                    &name,
                ),
                palette,
                cx,
                |step, chosen| {
                    if let Action::Do(Command::ShowItem { item, .. }) = step {
                        *item = chosen.clone();
                    }
                },
            ),
            self.step_switch(
                at,
                [
                    Key::AutomationShow,
                    Key::AutomationHide,
                    Key::AutomationToggle,
                ],
                to,
                palette,
                cx,
            ),
        ]
    }

    /// The filter whose settings are given back.
    fn settings_parts(
        &mut self,
        filter: &FilterRef,
        at: At,
        choices: &Choices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let chosen = self.filter_choice(filter, at, choices, palette, cx);
        let now = choices.filters.iter().find(|held| held.value.0 == *filter);
        let now = now.map(|held| held.value.1.clone());
        let take = now.map(|now| {
            self.button(
                &format!("{}-take", at.id()),
                (
                    say(Key::AutomationTakeSettings),
                    named(Key::AutomationTakeSettings, at),
                ),
                ButtonKind::Quiet,
                palette,
                cx,
                move |view, cx| {
                    let now = now.clone();
                    let take = |step: &mut Action| {
                        if let Action::Do(Command::SetFilter { settings, .. }) = step {
                            *settings = now;
                        }
                    };
                    view.set_step(at, take, cx);
                },
            )
        });
        let mut parts = vec![chosen];
        parts.extend(take);
        parts.push(word(say(Key::AutomationSettingsAsOf), palette).into_any_element());
        parts
    }

    /// The sound and its level.
    fn volume_parts(
        &mut self,
        (sound, db): (&SoundRef, i8),
        at: At,
        choices: &Choices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        vec![
            self.sound_choice(sound, at, choices, palette, cx),
            self.step_text(
                (at, Key::AutomationLevel),
                &db.to_string(),
                NUMBER,
                cx,
                |step, text| {
                    let range = limits::SILENT_DB..=limits::LOUDEST_DB;
                    let read = text.trim().parse().ok().filter(|db| range.contains(db));
                    if let (Action::Do(Command::SetVolume { db, .. }), Some(read)) = (step, read) {
                        *db = read;
                    }
                    read.is_some()
                },
            ),
            word(say(Key::AutomationDb), palette).into_any_element(),
        ]
    }

    /// The animation.
    fn animation_parts(
        &mut self,
        animation: &str,
        at: At,
        choices: &Choices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let all: Vec<Named<String>> = choices
            .animations
            .iter()
            .map(|animation| Named {
                name: animation.name.clone(),
                value: animation.id.clone(),
            })
            .collect();
        vec![self.step_named(
            (at, Key::AutomationAnimation),
            &all,
            (|held| held == animation, animation),
            palette,
            cx,
            |step, chosen| {
                if let Action::Do(Command::Animate { animation }) = step {
                    animation.clone_from(chosen);
                }
            },
        )]
    }

    /// How much is saved.
    fn clip_parts(
        &mut self,
        length: Option<u8>,
        at: At,
        choices: &Choices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let mut options = said(&[Key::AutomationWholeClip]);
        options.extend(choices.clips.iter().map(|seconds| {
            let seconds = seconds.to_string();
            SharedString::from(say_with(Key::AutomationShortClip, &[("seconds", &seconds)]))
        }));
        vec![self.step_choice(
            (at, Key::AutomationClipLength),
            &options,
            length.map_or(0, |place| usize::from(place) + 1),
            palette,
            cx,
            |step, place| {
                if let Action::Do(Command::SaveClip { length }) = step {
                    *length = place.checked_sub(1).and_then(|p| u8::try_from(p).ok());
                }
            },
        )]
    }

    /// The filter a step acts on; another brings its settings of now.
    fn filter_choice(
        &mut self,
        filter: &FilterRef,
        at: At,
        choices: &Choices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let name = format!("{} › {}", filter.item.scene.name, filter.item.name);
        let same = |held: &(FilterRef, _)| {
            held.0.place == filter.place
                && held.0.kind == filter.kind
                && held.0.item.id == filter.item.id
                && held.0.item.scene.id == filter.item.scene.id
        };
        self.step_named(
            (at, Key::AutomationFilter),
            &choices.filters,
            (same, &name),
            palette,
            cx,
            |step, (chosen, now)| match step {
                Action::Do(Command::SwitchFilter { filter, .. }) => *filter = chosen.clone(),
                Action::Do(Command::SetFilter { filter, settings }) => {
                    *filter = chosen.clone();
                    *settings = now.clone();
                }
                _ => {}
            },
        )
    }

    fn sound_choice(
        &mut self,
        sound: &SoundRef,
        at: At,
        choices: &Choices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        self.step_named(
            (at, Key::AutomationSound),
            &choices.sounds,
            (|held| held.target == sound.target, &sound.name),
            palette,
            cx,
            |step, chosen| {
                if let Action::Do(Command::SetVolume { sound, .. } | Command::Mute { sound, .. }) =
                    step
                {
                    *sound = chosen.clone();
                }
            },
        )
    }

    /// The variable a step changes, and its new value or what is added.
    fn variable_parts(
        &mut self,
        name: &str,
        change: &VariableChange,
        at: At,
        choices: &Choices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let all: Vec<Named<String>> = choices
            .variables
            .iter()
            .map(|name| Named {
                name: name.clone(),
                value: name.clone(),
            })
            .collect();
        let chosen = self.step_named(
            (at, Key::AutomationVariable),
            &all,
            (|held| held == name, name),
            palette,
            cx,
            |step, chosen| {
                if let Action::SetVariable { name, .. } = step {
                    name.clone_from(chosen);
                }
            },
        );
        let value = match change {
            VariableChange::Set(value) => {
                self.step_text((at, Key::AutomationValue), value, NAME, cx, |step, text| {
                    if let Action::SetVariable { change, .. } = step {
                        *change = VariableChange::Set(text.to_owned());
                    }
                    true
                })
            }
            VariableChange::Add(by) => self.step_text(
                (at, Key::AutomationAdded),
                &by.to_string(),
                NUMBER,
                cx,
                |step, text| {
                    let read = text.trim().replace(',', ".").parse::<f64>().ok();
                    let read = read.filter(|by| by.is_finite());
                    if let (Action::SetVariable { change, .. }, Some(by)) = (step, read) {
                        *change = VariableChange::Add(by);
                    }
                    read.is_some()
                },
            ),
        };
        vec![chosen, value]
    }
}
