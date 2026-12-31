//! The conditions of the rule being edited: groups in groups, each check
//! with what it is worth now.

use std::rc::Rc;

use gpui::{div, prelude::*, AnyElement, Context, Div, Role, SharedString};
use openrecord_domain::automation::{
    limits, minute_text, parse_minute, Check, Compare, Condition, Date, Group, ItemRef, Join,
    RecordingState, Rule, SceneRef, Side, SoundRef, StreamState, Test, Weekdays,
};
use openrecord_domain::studio::StudioCanvas;

use super::choices::{Choices, Named};
use super::controls::{line, word};
use super::draft::{
    add, check_mut, group_mut, inner_group, parse_seconds, remove, seconds_text, Path,
};
use super::kinds::CheckKind;
use super::{words, AutomationView};
use crate::components::{status_dot, ButtonKind, IconName};
use crate::locale::{say, say_with, Key};
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};

/// Width of the field of a name, of a short number, of a time and of a
/// date.
pub(super) const NAME: f32 = 170.0;
pub(super) const NUMBER: f32 = 64.0;
const TIME: f32 = 72.0;
const DATE: f32 = 108.0;

/// The words of a choice, for a drop-down.
pub(super) fn said(keys: &[Key]) -> Vec<SharedString> {
    keys.iter()
        .map(|key| SharedString::new_static(say(*key)))
        .collect()
}

/// The place of `value` in `all`.
pub(super) fn place_of<T: PartialEq>(all: &[T], value: &T) -> usize {
    all.iter().position(|held| held == value).unwrap_or(0)
}

/// The options of a list of the project with `chosen`, and its place: when
/// it is gone it is named first, and said to be.
pub(super) fn with_chosen<T>(
    all: &[Named<T>],
    is_chosen: impl Fn(&T) -> bool,
    name: &str,
) -> (Vec<SharedString>, usize, bool) {
    let mut options: Vec<SharedString> = all.iter().map(|one| one.name.clone().into()).collect();
    if let Some(place) = all.iter().position(|one| is_chosen(&one.value)) {
        return (options, place, false);
    }
    options.insert(0, say_with(Key::AutomationGone, &[("name", name)]).into());
    (options, 0, true)
}

/// `path` as a person counts, `2.1`.
fn place_text(path: &[usize]) -> String {
    let places: Vec<String> = path.iter().map(|place| (place + 1).to_string()).collect();
    places.join(".")
}

/// The name of a control of the group at `path`; the outer one needs no
/// number.
fn named_group(part: Key, path: &[usize]) -> String {
    if path.is_empty() {
        return say(part).to_owned();
    }
    let place = place_text(path);
    say_with(
        Key::AutomationGroupPart,
        &[("part", say(part)), ("place", &place)],
    )
}

/// The name of a control of the check at `path`.
fn named(part: Key, path: &[usize]) -> String {
    let place = place_text(path);
    say_with(
        Key::AutomationCheckPart,
        &[("part", say(part)), ("place", &place)],
    )
}

const JOINS: [Join; 3] = [Join::All, Join::Any, Join::None];
const STREAMS: [StreamState; 3] = [
    StreamState::Live,
    StreamState::Reconnecting,
    StreamState::Failed,
];
const RECORDINGS: [RecordingState; 2] = [RecordingState::Running, RecordingState::Paused];
const SIDES: [Side; 2] = [Side::Above, Side::Below];
const COMPARES: [Compare; 3] = [Compare::Is, Compare::Above, Compare::Below];
const DAYS: [(Key, Key); 7] = [
    (Key::AutomationMon, Key::AutomationMonday),
    (Key::AutomationTue, Key::AutomationTuesday),
    (Key::AutomationWed, Key::AutomationWednesday),
    (Key::AutomationThu, Key::AutomationThursday),
    (Key::AutomationFri, Key::AutomationFriday),
    (Key::AutomationSat, Key::AutomationSaturday),
    (Key::AutomationSun, Key::AutomationSunday),
];

impl AutomationView {
    /// Change the test at `path`, leaving its fields as they are.
    fn set_test(
        &mut self,
        path: &[usize],
        change: impl FnOnce(&mut Check),
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(editing) = &mut self.editing {
            if let Some(check) = check_mut(&mut editing.rule.when, path) {
                change(check);
            }
            self.edited(cx);
        }
    }

    /// The group at `path` and what is in it. `answers` are those of its
    /// checks and of the ones after it.
    pub(super) fn group(
        &mut self,
        group: &Group,
        path: &Path,
        answers: &mut dyn Iterator<Item = Option<bool>>,
        choices: &Choices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let id = format!("group-{}", place_text(path));
        let mut rows: Vec<AnyElement> = Vec::new();
        for (place, part) in group.of.iter().enumerate() {
            let mut at = path.clone();
            at.push(place);
            rows.push(match part {
                Condition::Check(check) => {
                    let answer = answers.next().flatten();
                    self.check(check, &at, answer, choices, palette, cx)
                }
                Condition::Group(inner) => self
                    .group(inner, &at, answers, choices, palette, cx)
                    .into_any_element(),
            });
        }
        let joins = said(&[
            Key::AutomationJoinAll,
            Key::AutomationJoinAny,
            Key::AutomationJoinNone,
        ]);
        let outer = path.is_empty();
        let name = named_group(Key::AutomationJoin, path);
        let at = path.clone();
        let join = self.select(
            &format!("{id}-join"),
            name,
            &joins,
            place_of(&JOINS, &group.join),
            palette,
            cx,
            move |view, place, cx| {
                if let Some(editing) = &mut view.editing {
                    if let Some(group) = group_mut(&mut editing.rule.when, &at) {
                        group.join = JOINS[place.min(JOINS.len() - 1)];
                    }
                    view.edited(cx);
                }
            },
        );
        let at = path.clone();
        let take_out = (!outer).then(|| {
            let name = named_group(Key::AutomationRemove, path);
            self.icon_button(
                &format!("{id}-remove"),
                IconName::Close,
                name,
                palette,
                cx,
                move |view, cx| view.remove_condition(&at, cx),
            )
        });
        let head = line().child(join).child(div().flex_1()).children(take_out);
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .when(!outer, |group| {
                group
                    .p(px(spacing::S))
                    .rounded(px(radius::MD))
                    .border_1()
                    .border_color(palette.border)
            })
            .child(head)
            .children(rows)
            .child(self.add_condition(group.join, path, &id, choices, palette, cx))
    }

    /// The buttons that add a check or a group to the group at `path`.
    fn add_condition(
        &mut self,
        join: Join,
        path: &Path,
        id: &str,
        choices: &Choices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let full = self
            .editing
            .as_ref()
            .is_some_and(|editing| editing.rule.when.checks().len() >= limits::CHECKS);
        if full {
            return line().child(word(say(Key::AutomationFull), palette));
        }
        let first = CheckKind::ALL.iter().find_map(|kind| kind.start(choices));
        let at = path.clone();
        let check = first.map(|test| {
            let name = named_group(Key::AutomationAddCheck, path);
            self.button(
                &format!("{id}-add"),
                (say(Key::AutomationAddCheck), name),
                ButtonKind::Secondary,
                palette,
                cx,
                move |view, cx| {
                    let part = Condition::Check(Check::new(test.clone()));
                    view.add_part(&at, part, "kind", cx);
                },
            )
        });
        let at = path.clone();
        let group = (path.len() + 1 < limits::DEPTH).then(|| {
            let name = named_group(Key::AutomationAddGroup, path);
            self.button(
                &format!("{id}-add-group"),
                (say(Key::AutomationAddGroup), name),
                ButtonKind::Quiet,
                palette,
                cx,
                move |view, cx| view.add_part(&at, inner_group(join), "join", cx),
            )
        });
        line().children(check).children(group)
    }

    /// Add `part` to the group at `path` and move the keyboard to its
    /// `control`.
    fn add_part(
        &mut self,
        path: &[usize],
        part: Condition,
        control: &str,
        cx: &mut Context<'_, Self>,
    ) {
        let mut added = None;
        self.change_rule(|rule| added = add(&mut rule.when, path, part), cx);
        if let Some(at) = added {
            let kind = if control == "join" { "group" } else { "check" };
            let id = format!("{kind}-{}-{control}", place_text(&at));
            self.pending_focus = Some(self.handle(&id, cx));
        }
    }

    /// Take out the condition at `path`; the keyboard goes to the button that
    /// adds one to its group.
    fn remove_condition(&mut self, path: &[usize], cx: &mut Context<'_, Self>) {
        self.change_rule(|rule| remove(&mut rule.when, path), cx);
        let group = path.split_last().map_or(&[][..], |(_, group)| group);
        let id = format!("group-{}-add", place_text(group));
        self.pending_focus = Some(self.handle(&id, cx));
    }

    /// The check at `path`, worth `answer` now.
    fn check(
        &mut self,
        check: &Check,
        path: &Path,
        answer: Option<bool>,
        choices: &Choices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let id = format!("check-{}", place_text(path));
        let event = check.test.is_event();
        let (truth, tone) = words::truth(answer);
        // An event is a moment: there is nothing to show between two.
        let truth = if event { Key::AutomationIsEvent } else { truth };
        let state = div()
            .id(SharedString::from(format!("{id}-state")))
            .role(Role::Status)
            .aria_label(say(truth))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(spacing::XS))
            .w(px(96.0))
            .when(!event, |state| state.child(status_dot(tone, palette)))
            .child(word(say(truth), palette));
        let kind = self.check_kind(check, path, &id, choices, palette, cx);
        let parts = self.test_parts(&check.test, path, &id, choices, palette, cx);
        let lasting = (!event).then(|| self.lasting(check, path, &id, palette, cx));
        let at = path.clone();
        let take_out = self.icon_button(
            &format!("{id}-remove"),
            IconName::Close,
            named(Key::AutomationRemove, path),
            palette,
            cx,
            move |view, cx| view.remove_condition(&at, cx),
        );
        div()
            .id(SharedString::from(id))
            .role(Role::Group)
            .aria_label(named(Key::AutomationCondition, path))
            .child(
                line()
                    .child(state)
                    .child(kind)
                    .children(parts)
                    .children(lasting.into_iter().flatten())
                    .child(div().flex_1())
                    .child(take_out),
            )
            .into_any_element()
    }

    /// The drop-down of the kind of the check at `path`: the kinds the
    /// project has something for, and its own.
    fn check_kind(
        &mut self,
        check: &Check,
        path: &Path,
        id: &str,
        choices: &Choices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let own = CheckKind::of(&check.test);
        let offered: Vec<(CheckKind, Option<Test>)> = CheckKind::ALL
            .into_iter()
            .map(|kind| (kind, kind.start(choices)))
            .filter(|(kind, start)| start.is_some() || *kind == own)
            .collect();
        let labels: Vec<Key> = offered.iter().map(|(kind, _)| kind.label()).collect();
        let chosen = offered.iter().position(|(kind, _)| *kind == own);
        let at = path.clone();
        self.select(
            &format!("{id}-kind"),
            named(Key::AutomationKind, path),
            &said(&labels),
            chosen.unwrap_or(0),
            palette,
            cx,
            move |view, place, cx| {
                let start = offered.get(place).and_then(|(_, start)| start.clone());
                if let Some(test) = start {
                    let put = |rule: &mut Rule| {
                        if let Some(check) = check_mut(&mut rule.when, &at) {
                            *check = Check::new(test);
                        }
                    };
                    view.change_rule(put, cx);
                }
            },
        )
    }

    /// "Not", and for how long.
    fn lasting(
        &mut self,
        check: &Check,
        path: &Path,
        id: &str,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let at = path.clone();
        let not = self.chip(
            &format!("{id}-not"),
            (say(Key::AutomationNot), named(Key::AutomationNotName, path)),
            check.negated,
            palette,
            cx,
            move |view, cx| view.set_test(&at, |check| check.negated = !check.negated, cx),
        );
        let (at, place) = (path.clone(), path.clone());
        let text = if check.for_ms == 0 {
            String::new()
        } else {
            seconds_text(check.for_ms)
        };
        let seconds = self.field(
            &format!("{id}-for"),
            move || named(Key::AutomationForName, &place),
            &text,
            NUMBER,
            cx,
            Rc::new(move |rule, text| {
                let read = parse_seconds(text).filter(|ms| *ms <= limits::LONGEST_MS);
                if let (Some(ms), Some(check)) = (read, check_mut(&mut rule.when, &at)) {
                    check.for_ms = ms;
                }
                read.is_some()
            }),
        );
        vec![
            not,
            word(say(Key::AutomationFor), palette).into_any_element(),
            seconds.into_any_element(),
            word(say(Key::AutomationSeconds), palette).into_any_element(),
        ]
    }

    /// A text of the test at `path`.
    fn test_text(
        &mut self,
        (id, part, path): (&str, Key, &Path),
        text: &str,
        width: f32,
        cx: &mut Context<'_, Self>,
        put: impl Fn(&mut Test, &str) -> bool + 'static,
    ) -> AnyElement {
        let (at, place) = (path.clone(), path.clone());
        self.field(
            &format!("{id}-{}", part as usize),
            move || named(part, &place),
            text,
            width,
            cx,
            Rc::new(move |rule, text| {
                check_mut(&mut rule.when, &at).is_some_and(|check| put(&mut check.test, text))
            }),
        )
        .into_any_element()
    }

    /// A drop-down of the test at `path`.
    fn test_choice(
        &mut self,
        (id, part, path): (&str, Key, &Path),
        options: &[SharedString],
        chosen: usize,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
        put: impl Fn(&mut Test, usize) + 'static,
    ) -> AnyElement {
        let at = path.clone();
        self.select(
            &format!("{id}-{}", part as usize),
            named(part, path),
            options,
            chosen,
            palette,
            cx,
            move |view, place, cx| view.set_test(&at, |check| put(&mut check.test, place), cx),
        )
    }

    /// The controls of what the test at `path` looks at.
    fn test_parts(
        &mut self,
        test: &Test,
        path: &Path,
        id: &str,
        choices: &Choices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        match test {
            Test::ProgramInFront { program, title } => {
                self.front_parts((program, title), path, id, palette, cx)
            }
            Test::ProgramRuns { program }
            | Test::ProgramStarts { program }
            | Test::ProgramEnds { program } => self.program_parts(program, path, id, palette, cx),
            Test::Sound { of, side, db } => {
                self.sound_parts((of, *side, *db), path, id, choices, palette, cx)
            }
            Test::Time { from, to, days } => {
                self.time_parts((*from, *to, *days), path, id, palette, cx)
            }
            Test::Dates { from, to } => self.date_parts((*from, *to), path, id, palette, cx),
            Test::SceneOnAir { canvas, scene } => {
                self.scene_parts((scene, *canvas), path, id, choices, palette, cx)
            }
            Test::Stream(state) => vec![self.test_choice(
                (id, Key::AutomationState, path),
                &said(&[
                    Key::AutomationLive,
                    Key::AutomationReconnecting,
                    Key::AutomationChannelFailed,
                ]),
                place_of(&STREAMS, state),
                palette,
                cx,
                |test, place| *test = Test::Stream(STREAMS[place.min(STREAMS.len() - 1)]),
            )],
            Test::Recording(state) => vec![self.test_choice(
                (id, Key::AutomationState, path),
                &said(&[Key::AutomationRecordingRuns, Key::AutomationRecordingPaused]),
                place_of(&RECORDINGS, state),
                palette,
                cx,
                |test, place| *test = Test::Recording(RECORDINGS[place.min(1)]),
            )],
            Test::ItemShown { item } | Test::ItemOnAir { item } => {
                self.item_parts(item, path, id, choices, palette, cx)
            }
            Test::Variable { name, how, value } => {
                self.variable_test((name, *how, value), path, id, choices, palette, cx)
            }
            Test::PluginEvent { plugin, name } => {
                self.event_parts((plugin, name), path, id, palette, cx)
            }
        }
    }

    /// The program and the title of the window in front.
    fn front_parts(
        &mut self,
        (program, title): (&str, &str),
        path: &Path,
        id: &str,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let mut parts = self.program_parts(program, path, id, palette, cx);
        parts.push(word(say(Key::AutomationTitleHolds), palette).into_any_element());
        parts.push(self.test_text(
            (id, Key::AutomationTitle, path),
            title,
            NAME,
            cx,
            |test, text| {
                if let Test::ProgramInFront { title, .. } = test {
                    text.clone_into(title);
                }
                true
            },
        ));
        parts
    }

    /// The sound, the side and the level.
    fn sound_parts(
        &mut self,
        (of, side, db): (&SoundRef, Side, i8),
        path: &Path,
        id: &str,
        choices: &Choices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let (options, chosen, gone) =
            with_chosen(&choices.sounds, |sound| sound.target == of.target, &of.name);
        let sounds: Vec<_> = choices.sounds.iter().map(|s| s.value.clone()).collect();
        vec![
            self.test_choice(
                (id, Key::AutomationSound, path),
                &options,
                chosen,
                palette,
                cx,
                move |test, place| {
                    let sound = sounds.get(place.saturating_sub(usize::from(gone)));
                    if let (Test::Sound { of, .. }, Some(sound)) = (test, sound) {
                        *of = sound.clone();
                    }
                },
            ),
            self.test_choice(
                (id, Key::AutomationSide, path),
                &said(&[Key::AutomationAbove, Key::AutomationBelow]),
                place_of(&SIDES, &side),
                palette,
                cx,
                |test, place| {
                    if let Test::Sound { side, .. } = test {
                        *side = SIDES[place.min(1)];
                    }
                },
            ),
            self.test_text(
                (id, Key::AutomationLevel, path),
                &db.to_string(),
                NUMBER,
                cx,
                |test, text| {
                    let read = text.trim().parse().ok();
                    let read = read.filter(|db| (limits::SILENT_DB..=0).contains(db));
                    if let (Test::Sound { db, .. }, Some(read)) = (test, read) {
                        *db = read;
                    }
                    read.is_some()
                },
            ),
            word(say(Key::AutomationDb), palette).into_any_element(),
        ]
    }

    /// The two days.
    fn date_parts(
        &mut self,
        (from, to): (Date, Date),
        path: &Path,
        id: &str,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let from = self.test_text(
            (id, Key::AutomationFirstDay, path),
            &from.to_string(),
            DATE,
            cx,
            |test, text| {
                let read = Date::parse(text);
                if let (Test::Dates { from, .. }, Some(read)) = (test, read) {
                    *from = read;
                }
                read.is_some()
            },
        );
        let to = self.test_text(
            (id, Key::AutomationLastDay, path),
            &to.to_string(),
            DATE,
            cx,
            |test, text| {
                let read = Date::parse(text);
                if let (Test::Dates { to, .. }, Some(read)) = (test, read) {
                    *to = read;
                }
                read.is_some()
            },
        );
        vec![from, word("–", palette).into_any_element(), to]
    }

    /// The scene and the canvas.
    fn scene_parts(
        &mut self,
        (scene, canvas): (&SceneRef, StudioCanvas),
        path: &Path,
        id: &str,
        choices: &Choices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let (options, chosen, gone) =
            with_chosen(&choices.scenes, |held| held.id == scene.id, &scene.name);
        let scenes: Vec<_> = choices.scenes.iter().map(|s| s.value.clone()).collect();
        vec![
            self.test_choice(
                (id, Key::AutomationScene, path),
                &options,
                chosen,
                palette,
                cx,
                move |test, place| {
                    let scene = scenes.get(place.saturating_sub(usize::from(gone)));
                    if let (Test::SceneOnAir { scene: held, .. }, Some(scene)) = (test, scene) {
                        *held = scene.clone();
                    }
                },
            ),
            self.test_choice(
                (id, Key::AutomationCanvas, path),
                &said(&[Key::AutomationPc, Key::AutomationMobile]),
                place_of(&StudioCanvas::ALL, &canvas),
                palette,
                cx,
                |test, place| {
                    if let Test::SceneOnAir { canvas, .. } = test {
                        *canvas = StudioCanvas::ALL[place.min(1)];
                    }
                },
            ),
        ]
    }

    /// The source.
    fn item_parts(
        &mut self,
        item: &ItemRef,
        path: &Path,
        id: &str,
        choices: &Choices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let name = format!("{} › {}", item.scene.name, item.name);
        let same = |held: &ItemRef| held.id == item.id && held.scene.id == item.scene.id;
        let (options, chosen, gone) = with_chosen(&choices.items, same, &name);
        let items: Vec<_> = choices.items.iter().map(|i| i.value.clone()).collect();
        vec![self.test_choice(
            (id, Key::AutomationItem, path),
            &options,
            chosen,
            palette,
            cx,
            move |test, place| {
                let item = items.get(place.saturating_sub(usize::from(gone)));
                if let (
                    Test::ItemShown { item: held } | Test::ItemOnAir { item: held },
                    Some(item),
                ) = (test, item)
                {
                    *held = item.clone();
                }
            },
        )]
    }

    /// The variable and what it is compared with.
    fn variable_test(
        &mut self,
        (name, how, value): (&str, Compare, &str),
        path: &Path,
        id: &str,
        choices: &Choices,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let variables: Vec<Named<String>> = choices
            .variables
            .iter()
            .map(|name| Named {
                name: name.clone(),
                value: name.clone(),
            })
            .collect();
        let (options, chosen, gone) = with_chosen(&variables, |held| held == name, name);
        vec![
            self.test_choice(
                (id, Key::AutomationVariable, path),
                &options,
                chosen,
                palette,
                cx,
                move |test, place| {
                    let chosen = variables.get(place.saturating_sub(usize::from(gone)));
                    if let (Test::Variable { name, .. }, Some(chosen)) = (test, chosen) {
                        name.clone_from(&chosen.value);
                    }
                },
            ),
            self.test_choice(
                (id, Key::AutomationCompare, path),
                &said(&[
                    Key::AutomationIs,
                    Key::AutomationMoreThan,
                    Key::AutomationLessThan,
                ]),
                place_of(&COMPARES, &how),
                palette,
                cx,
                |test, place| {
                    if let Test::Variable { how, .. } = test {
                        *how = COMPARES[place.min(COMPARES.len() - 1)];
                    }
                },
            ),
            self.test_text(
                (id, Key::AutomationValue, path),
                value,
                NAME,
                cx,
                |test, text| {
                    if let Test::Variable { value, .. } = test {
                        text.clone_into(value);
                    }
                    true
                },
            ),
        ]
    }

    /// The event and the plugin.
    fn event_parts(
        &mut self,
        (plugin, name): (&str, &str),
        path: &Path,
        id: &str,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        vec![
            self.test_text(
                (id, Key::AutomationEvent, path),
                name,
                NAME,
                cx,
                |test, text| {
                    if let Test::PluginEvent { name, .. } = test {
                        text.clone_into(name);
                    }
                    true
                },
            ),
            word(say(Key::AutomationOfPlugin), palette).into_any_element(),
            self.test_text(
                (id, Key::AutomationPlugin, path),
                plugin,
                NAME,
                cx,
                |test, text| {
                    if let Test::PluginEvent { plugin, .. } = test {
                        text.clone_into(plugin);
                    }
                    true
                },
            ),
        ]
    }

    /// The program's field, and the open ones to choose from.
    fn program_parts(
        &mut self,
        program: &str,
        path: &Path,
        id: &str,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        fn put(test: &mut Test, name: &str) {
            if let Test::ProgramInFront { program, .. }
            | Test::ProgramRuns { program }
            | Test::ProgramStarts { program }
            | Test::ProgramEnds { program } = test
            {
                name.clone_into(program);
            }
        }
        let field = self.test_text(
            (id, Key::AutomationProgram, path),
            program,
            NAME,
            cx,
            |test, text| {
                put(test, text);
                true
            },
        );
        let mut parts = vec![field];
        if !self.programs.is_empty() {
            let open = self.programs.clone();
            let mut options = said(&[Key::AutomationOpenPrograms]);
            options.extend(open.iter().cloned().map(SharedString::from));
            let at = path.clone();
            parts.push(self.select(
                &format!("{id}-open"),
                named(Key::AutomationOpenPrograms, path),
                &options,
                0,
                palette,
                cx,
                move |view, place, cx| {
                    let chosen = place.checked_sub(1).and_then(|place| open.get(place));
                    if let Some(chosen) = chosen {
                        view.set_test(&at, |check| put(&mut check.test, chosen), cx);
                        // The field shows it.
                        let field = format!(
                            "check-{}-{}",
                            place_text(&at),
                            Key::AutomationProgram as usize
                        );
                        view.fields.remove(&field);
                    }
                },
            ));
        }
        parts
    }

    /// From when to when, and which days.
    fn time_parts(
        &mut self,
        (from, to, days): (u16, u16, Weekdays),
        path: &Path,
        id: &str,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let first = self.test_text(
            (id, Key::AutomationFrom, path),
            &minute_text(from),
            TIME,
            cx,
            |test, text| {
                let read = parse_minute(text);
                if let (Test::Time { from, .. }, Some(read)) = (test, read) {
                    *from = read;
                }
                read.is_some()
            },
        );
        let last = self.test_text(
            (id, Key::AutomationTo, path),
            &minute_text(to),
            TIME,
            cx,
            |test, text| {
                let read = parse_minute(text);
                if let (Test::Time { to, .. }, Some(read)) = (test, read) {
                    *to = read;
                }
                read.is_some()
            },
        );
        let mut parts = vec![first, word("–", palette).into_any_element(), last];
        for (day, (short, name)) in (0_u8..).zip(DAYS) {
            let at = path.clone();
            parts.push(self.chip(
                &format!("{id}-day-{day}"),
                (say(short), named(name, path)),
                days.has(day),
                palette,
                cx,
                move |view, cx| {
                    let turn = |check: &mut Check| {
                        if let Test::Time { days, .. } = &mut check.test {
                            *days = days.toggled(day);
                        }
                    };
                    view.set_test(&at, turn, cx);
                },
            ));
        }
        parts
    }
}
