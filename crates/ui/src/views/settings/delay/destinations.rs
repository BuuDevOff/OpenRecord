//! The delay of each channel on the Instant Delay page (`TASK.md` 17.8a,
//! 17.8b, 17.10b; ADR-0282): one delay for all or one each, the
//! Competitive Protection minimum, and per channel its delay, whether
//! Competitive Protection covers it and whether it may play below the
//! minimum, with a warning in words for each public channel that plays
//! below it. Who is covered follows the platform until the user changes it
//! (ADR-0314).
//!
//! The plan and the channels are read through the preferences and the
//! destinations ports on the background executor; every change is saved
//! at once, one at a time. A field that does not read as a delay keeps
//! its text and says why with the domain's message, and nothing is saved.
//! A change that makes a large drop in a channel's delay asks first, when
//! the page asks before a large drop. The settings of channels removed
//! since are dropped when the section reads them, so that a new channel
//! given a removed one's number never inherits its choices. The next Go
//! Live uses the plan; a stream already running keeps its delays.

use crate::views::settings::page::{row, section_title, settings_panel};
use std::sync::Arc;

use gpui::{
    div, prelude::*, App, Context, Div, Entity, FontWeight, Role, SharedString, Stateful,
    Subscription, Toggled,
};
use openrecord_application::ports::destinations::DestinationRepository;
use openrecord_application::ports::preferences::{
    DelayPlanPreferences, DelayPreferences, DestinationDelaySetting, PreferencesStore,
};
use openrecord_application::services::delay_multistream::{Exposure, MinimumNote, ResolvedPlan};
use openrecord_application::services::live::delay::plan::{exposure, resolve, StreamedDestination};
use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::delay::{DelayError, StreamDelay};
use openrecord_domain::stream::Destination;

use super::super::page::{error_note, note};
use super::super::SettingsView;
use super::draft::error_key;
use super::moved::{moved, Moved};
use super::note_saved;
use crate::components::{
    button, choice, field, toggle, ButtonKind, FieldMessage, OnChange, TextInput, TextInputEvent,
    SWITCH_RADIUS,
};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};

/// Room in a delay field.
const FIELD_BYTES: usize = 16;
/// The focus handle of the mode choice.
const MODE: &str = "delay-plan-mode";
/// The focus handles of the allow-below switches, by destination.
const ALLOW: &str = "delay-plan-allow";
/// The focus handles of the switches that cover a channel with Competitive
/// Protection, by destination.
const COVER: &str = "delay-plan-cover";
/// The focus handles of the question's answers: keep, then lower.
const ANSWER: &str = "delay-plan-answer";

/// One channel as the section lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Listed {
    /// The channel.
    pub(super) id: DestinationId,
    /// What the user called it.
    pub(super) name: String,
    /// Whether it is public, by its platform.
    pub(super) exposure: Exposure,
    /// Whether it is on, so that Go Live streams it.
    pub(super) on: bool,
    /// The canvas a delay takes it off, if one does.
    pub(super) moved: Option<Moved>,
}

impl Listed {
    fn of(destination: &Destination) -> Self {
        Self {
            id: destination.id,
            name: destination.channel.clone(),
            exposure: Exposure::of_platform(&destination.platform),
            on: destination.enabled,
            moved: None,
        }
    }
}

/// A delay field and what it last said.
#[derive(Debug)]
struct DelayField {
    input: Entity<TextInput>,
    problem: Option<DelayError>,
    _event: Subscription,
}

/// Which field of the section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    /// The Competitive Protection minimum.
    Minimum,
    /// A channel's own delay.
    Channel(DestinationId),
}

/// The section's state.
#[derive(Debug, Default)]
pub(super) struct PlanRow {
    /// The plan as last read or saved and the channels; `None` until the
    /// first answer.
    shown: Option<(DelayPlanPreferences, Vec<Listed>)>,
    /// A read or a save is in flight.
    busy: bool,
    /// Why the last read or save failed.
    problem: Option<String>,
    /// The minimum's field, made once the plan is read.
    minimum: Option<DelayField>,
    /// Each channel's delay field.
    channels: Vec<(DestinationId, DelayField)>,
    /// The language the fields are named in.
    language: Option<Language>,
    /// A change with a large drop, waiting for the user's answer.
    pending: Option<DelayPlanPreferences>,
}

impl PlanRow {
    fn needs_read(&self) -> bool {
        self.shown.is_none() && !self.busy && self.problem.is_none()
    }

    /// The page is left: the channels may change before it comes back, so
    /// they and the plan are read again then, and a question it asked is
    /// dropped.
    pub(super) fn leave(&mut self) {
        self.shown = None;
        self.pending = None;
        self.problem = None;
    }

    /// The channels, as last read.
    pub(super) fn channel_names(&self) -> Vec<(DestinationId, String)> {
        self.shown.as_ref().map_or_else(Vec::new, |(_, channels)| {
            channels
                .iter()
                .map(|channel| (channel.id, channel.name.clone()))
                .collect()
        })
    }

    /// The longest delay a channel could play with `target` as the one
    /// delay, by the plan shown.
    pub(super) fn longest(&self, target: StreamDelay) -> StreamDelay {
        self.shown
            .as_ref()
            .map_or(target, |(plan, _)| plan.longest(target))
    }

    fn field_mut(&mut self, which: Which) -> Option<&mut DelayField> {
        match which {
            Which::Minimum => self.minimum.as_mut(),
            Which::Channel(id) => self
                .channels
                .iter_mut()
                .find(|(channel, _)| *channel == id)
                .map(|(_, field)| field),
        }
    }
}

/// One switch of a channel's row.
struct SwitchOf {
    /// Its element and focus tag.
    tag: &'static str,
    on: bool,
    /// Its accessible name, with the channel's.
    label: Key,
    /// The words before it.
    short: Key,
    press: fn(&mut SettingsView, DestinationId, &mut Context<'_, SettingsView>),
}

/// The plan with `setting` kept for its channel; `None` when the plan
/// holds too many channels already.
fn with_setting(
    plan: &DelayPlanPreferences,
    setting: DestinationDelaySetting,
) -> Option<DelayPlanPreferences> {
    let mut next = plan.clone();
    next.set(setting).then_some(next)
}

/// What `plan` keeps for `id`, or nothing set.
fn setting_of(plan: &DelayPlanPreferences, id: DestinationId) -> DestinationDelaySetting {
    plan.setting(id)
        .copied()
        .unwrap_or(DestinationDelaySetting::unset(id))
}

/// The warning of each public channel `plan` leaves below the minimum
/// with `target` as the one delay, and the line of each it raises, in
/// `language`, in the channels' order.
pub(super) fn plan_lines(
    plan: &DelayPlanPreferences,
    target: StreamDelay,
    channels: &[Listed],
    language: Language,
) -> Vec<(bool, String)> {
    let resolved = resolved(plan, target, channels);
    channels
        .iter()
        .filter_map(|channel| {
            let played = resolved.of(channel.id)?;
            let seconds = |delay: StreamDelay| delay.seconds().to_string();
            match played.note? {
                MinimumNote::BelowMinimum { minimum } => Some((
                    true,
                    fill(
                        Key::DelayPlanBelowMinimum,
                        language,
                        &[
                            ("name", channel.name.as_str()),
                            ("seconds", seconds(played.target).as_str()),
                            ("minimum", seconds(minimum).as_str()),
                        ],
                    ),
                )),
                MinimumNote::Raised { minimum } => Some((
                    false,
                    fill(
                        Key::DelayPlanRaised,
                        language,
                        &[
                            ("name", channel.name.as_str()),
                            ("minimum", seconds(minimum).as_str()),
                        ],
                    ),
                )),
            }
        })
        .collect()
}

/// The line of each channel that streams another canvas than its own as
/// long as `plan`, with `target` as the one delay, delays a channel that
/// is on: Go Live then streams the program to all of them.
pub(super) fn moved_lines(
    plan: &DelayPlanPreferences,
    target: StreamDelay,
    channels: &[Listed],
    language: Language,
) -> Vec<String> {
    let resolved = resolved(plan, target, channels);
    let delayed = |channel: &Listed| {
        channel.on
            && resolved
                .of(channel.id)
                .is_some_and(|played| !played.target.is_off())
    };
    if !channels.iter().any(delayed) {
        return Vec::new();
    }
    channels
        .iter()
        .filter_map(|channel| Some(channel.moved.as_ref()?.line(&channel.name, language)))
        .collect()
}

/// What every channel of `channels` would play under `plan`, with
/// `target` as the one delay.
fn resolved(plan: &DelayPlanPreferences, target: StreamDelay, channels: &[Listed]) -> ResolvedPlan {
    let streamed: Vec<StreamedDestination> = channels
        .iter()
        .map(|channel| StreamedDestination {
            destination: channel.id,
            exposure: channel.exposure,
            relay: false,
        })
        .collect();
    let settings = DelayPreferences {
        target,
        ..DelayPreferences::DEFAULT
    };
    resolve(&settings, plan, &streamed)
}

/// The first channel whose delay drops by a large step from `before` to
/// `after`, with the delay it would play.
pub(super) fn large_drop(
    before: &DelayPlanPreferences,
    after: &DelayPlanPreferences,
    target: StreamDelay,
    channels: &[Listed],
) -> Option<(String, StreamDelay)> {
    resolved(after, target, channels)
        .changes_from(&resolved(before, target, channels))
        .into_iter()
        .find(|change| change.large_drop)
        .and_then(|change| {
            let channel = channels
                .iter()
                .find(|channel| channel.id == change.destination)?;
            Some((channel.name.clone(), change.to))
        })
}

/// `plan` without the settings of channels `channels` does not list.
fn pruned(plan: &DelayPlanPreferences, channels: &[Listed]) -> DelayPlanPreferences {
    let mut kept = plan.clone();
    kept.destinations.retain(|setting| {
        channels
            .iter()
            .any(|channel| channel.id == setting.destination)
    });
    kept
}

/// The preferences and the destinations ports, if the services are
/// wired.
fn ports(cx: &App) -> Option<(Arc<dyn PreferencesStore>, Arc<dyn DestinationRepository>)> {
    cx.try_global::<UiServices>().map(|services| {
        (
            Arc::clone(&services.preferences),
            Arc::clone(&services.destinations),
        )
    })
}

impl SettingsView {
    /// The delay of each channel: the mode, the minimum, each channel and
    /// the warnings.
    pub(super) fn delay_plan_section(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        if self.delay.plan.needs_read() {
            self.read_delay_plan(cx);
        }
        let language = locale::language(cx);
        self.rename_plan_fields(language, cx);
        let panel = settings_panel(palette)
            .child(section_title(
                text(Key::DelayPlanSection, language),
                None,
                palette,
            ))
            .child(note(text(Key::DelayPlanHelp, language), palette));
        let problem = self
            .delay
            .plan
            .problem
            .clone()
            .map(|reason| error_note("delay-plan-problem", reason, palette));
        let Some((plan, channels)) = self.delay.plan.shown.clone() else {
            return panel
                .children(problem)
                .child(note(text(Key::DelayReading, language), palette));
        };
        let target = self
            .delay
            .saved
            .as_ref()
            .map_or(StreamDelay::OFF, |saved| saved.target);
        let mut panel = panel
            .child(self.delay_plan_mode(plan.per_destination, language, palette, cx))
            .children(self.delay_plan_field(Which::Minimum, language, palette));
        if channels.is_empty() {
            panel = panel.child(note(text(Key::DelayPlanNoChannels, language), palette));
        }
        for channel in &channels {
            panel = panel.child(self.delay_plan_channel(&plan, channel, language, palette, cx));
        }
        let lines = plan_lines(&plan, target, &channels, language);
        if let Some(pending) = self.delay.plan.pending.clone() {
            panel = panel.children(
                self.delay_plan_question(&plan, &pending, target, &channels, language, palette, cx),
            );
        }
        panel
            .children(lines.into_iter().enumerate().map(|(index, (warns, line))| {
                if warns {
                    error_note(format!("delay-plan-warning-{index}"), line, palette)
                        .into_any_element()
                } else {
                    note(line, palette).into_any_element()
                }
            }))
            .children(
                moved_lines(&plan, target, &channels, language)
                    .into_iter()
                    .map(|line| note(line, palette)),
            )
            .children(problem)
    }

    /// The question before a change with a large drop, and its answers.
    #[allow(clippy::too_many_arguments)]
    fn delay_plan_question(
        &mut self,
        plan: &DelayPlanPreferences,
        pending: &DelayPlanPreferences,
        target: StreamDelay,
        channels: &[Listed],
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let (name, to) = large_drop(plan, pending, target, channels)?;
        let seconds = to.seconds().to_string();
        let question = fill(
            Key::DelayPlanQuestion,
            language,
            &[("name", name.as_str()), ("seconds", seconds.as_str())],
        );
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(spacing::S))
                .child(
                    div()
                        .id("delay-plan-question")
                        .role(Role::Alert)
                        .child(note(question, palette)),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(spacing::S))
                        .child(self.delay_plan_answer(false, language, palette, cx))
                        .child(self.delay_plan_answer(true, language, palette, cx)),
                ),
        )
    }

    /// The answer that keeps the delays, or that saves the drop.
    fn delay_plan_answer(
        &mut self,
        lower: bool,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let (key, kind) = if lower {
            (Key::DelayQuickLower, ButtonKind::Secondary)
        } else {
            (Key::DelayQuickKeep, ButtonKind::Primary)
        };
        let label = text(key, language);
        let element = button((ANSWER, usize::from(lower)), label, kind, false, palette)
            .role(Role::Button)
            .aria_label(label);
        let focus = self.focus.get(ANSWER, u64::from(lower), cx);
        self.focusable(element, &focus, radius::MD, palette)
            .on_click(cx.listener(move |view, _, _, cx| view.answer_plan_question(lower, cx)))
    }

    /// The user's answer to the question: save the drop, or keep the
    /// delays and the fields as saved.
    fn answer_plan_question(&mut self, lower: bool, cx: &mut Context<'_, Self>) {
        let Some(pending) = self.delay.plan.pending.take() else {
            return;
        };
        if lower {
            self.persist_delay_plan(pending, cx);
        } else {
            self.make_plan_fields(cx);
        }
        cx.notify();
    }

    /// Save `next`, or ask first when it makes a large drop and the page
    /// asks before one.
    fn propose_delay_plan(&mut self, next: DelayPlanPreferences, cx: &mut Context<'_, Self>) {
        let Some((plan, channels)) = self.delay.plan.shown.clone() else {
            return;
        };
        let (target, asks) = self
            .delay
            .saved
            .as_ref()
            .map_or((StreamDelay::OFF, true), |saved| {
                (saved.target, saved.confirm_large_drop)
            });
        if asks && large_drop(&plan, &next, target, &channels).is_some() {
            self.delay.plan.pending = Some(next);
            cx.notify();
        } else {
            self.delay.plan.pending = None;
            self.persist_delay_plan(next, cx);
        }
    }

    /// One delay for all or one each, saved as soon as it is chosen.
    fn delay_plan_mode(
        &mut self,
        each: bool,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let labels: Vec<SharedString> = [Key::DelayPlanModeAll, Key::DelayPlanModeEach]
            .into_iter()
            .map(|key| text(key, language).into())
            .collect();
        let this = cx.entity().downgrade();
        let on_select: OnChange<usize> = std::rc::Rc::new(move |index, _, cx| {
            let _ = this.update(cx, |view, cx| {
                if let Some((plan, _)) = view.delay.plan.shown.clone() {
                    let per_destination = index == 1;
                    if plan.per_destination != per_destination {
                        view.propose_delay_plan(
                            DelayPlanPreferences {
                                per_destination,
                                ..plan
                            },
                            cx,
                        );
                    }
                }
            });
        });
        let focus = self.focus.get(MODE, 0, cx);
        let ringed = self.visible_focus.as_ref() == Some(&focus);
        let title = text(Key::DelayPlanModeTitle, language);
        row(
            title,
            "",
            Some(
                choice(
                    MODE,
                    &labels,
                    usize::from(each),
                    &focus,
                    ringed,
                    palette,
                    &on_select,
                )
                .aria_label(title)
                .into_any_element(),
            ),
            palette,
        )
    }

    /// The field of `which`, with its help or why its text is refused.
    fn delay_plan_field(&self, which: Which, language: Language, palette: &Palette) -> Option<Div> {
        let (input, problem, label, help) = match which {
            Which::Minimum => {
                let minimum = self.delay.plan.minimum.as_ref()?;
                (
                    minimum.input.clone(),
                    minimum.problem,
                    text(Key::DelayPlanMinimumLabel, language).to_owned(),
                    Key::DelayPlanMinimumHelp,
                )
            }
            Which::Channel(id) => {
                let (_, channel) = self
                    .delay
                    .plan
                    .channels
                    .iter()
                    .find(|(channel, _)| *channel == id)?;
                (
                    channel.input.clone(),
                    channel.problem,
                    input_label(&self.delay.plan, id, language),
                    Key::DelaySecondsHelp,
                )
            }
        };
        let message = match problem {
            Some(error) => FieldMessage::Error(text(error_key(error), language).into()),
            None => FieldMessage::Help(text(help, language).into()),
        };
        Some(
            div()
                .w(px(260.0))
                .child(field(label, input, message, palette)),
        )
    }

    /// One channel: its name and whether Competitive Protection covers it,
    /// its delay when each has one, the switch that covers it, and the one
    /// that allows it below the minimum.
    fn delay_plan_channel(
        &mut self,
        plan: &DelayPlanPreferences,
        channel: &Listed,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let covered = exposure(plan, channel.id, channel.exposure);
        let about_cover = match (covered, covered == channel.exposure) {
            (Exposure::Public, true) => Key::DelayPlanPublic,
            (Exposure::Exempt, true) => Key::DelayPlanExempt,
            (Exposure::Public, false) => Key::DelayPlanCovered,
            (Exposure::Exempt, false) => Key::DelayPlanLeftOut,
        };
        let about = div()
            .flex_1()
            .min_w(px(200.0))
            .flex()
            .flex_col()
            .gap(px(2.0))
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .child(channel.name.clone()),
            )
            .child(note(text(about_cover, language), palette));
        #[cfg(test)]
        let about = about.debug_selector(|| "delay-plan-about".to_owned());
        let mut row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(spacing::L))
            .child(about);
        if plan.per_destination {
            row =
                row.children(self.delay_plan_field(Which::Channel(channel.id), language, palette));
        }
        row = row.child(self.delay_plan_switch(
            channel,
            &SwitchOf {
                tag: COVER,
                on: covered == Exposure::Public,
                label: Key::DelayPlanCover,
                short: Key::DelayPlanCoverShort,
                press: Self::toggle_plan_cover,
            },
            language,
            palette,
            cx,
        ));
        if covered == Exposure::Public {
            row = row.child(self.delay_plan_switch(
                channel,
                &SwitchOf {
                    tag: ALLOW,
                    on: plan.below_minimum_allowed(channel.id),
                    label: Key::DelayPlanAllowBelow,
                    short: Key::DelayPlanAllowBelowShort,
                    press: Self::toggle_plan_allow,
                },
                language,
                palette,
                cx,
            ));
        }
        row
    }

    /// A switch of `channel`'s row, with its words before it.
    fn delay_plan_switch(
        &mut self,
        channel: &Listed,
        of: &SwitchOf,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let id = channel.id;
        let label = fill(of.label, language, &[("name", channel.name.as_str())]);
        let toggled = if of.on { Toggled::True } else { Toggled::False };
        let focus = self.focus.get(of.tag, id.get(), cx);
        let press = of.press;
        let switch = self
            .focusable(
                toggle((of.tag, id.get()), of.on, palette)
                    .role(Role::Switch)
                    .aria_label(SharedString::from(label))
                    .aria_toggled(toggled),
                &focus,
                SWITCH_RADIUS,
                palette,
            )
            .on_click(cx.listener(move |view, _, _, cx| press(view, id, cx)));
        div()
            .flex()
            .items_center()
            .gap(px(spacing::S))
            .child(div().child(text(of.short, language)))
            .child(switch)
    }

    /// Read the plan and the channels on the background executor.
    fn read_delay_plan(&mut self, cx: &mut Context<'_, Self>) {
        let Some((preferences, destinations)) = ports(cx) else {
            return;
        };
        self.delay.plan.busy = true;
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    let plan = preferences.delay_plan().map(Option::unwrap_or_default);
                    let channels = destinations.list().map(|channels| {
                        let mut moved = moved(&channels, &*destinations, &*preferences);
                        let listed = channels.iter().map(|channel| Listed {
                            moved: moved.remove(&channel.id),
                            ..Listed::of(channel)
                        });
                        listed.collect::<Vec<_>>()
                    });
                    plan.and_then(|plan| channels.map(|channels| (plan, channels)))
                })
                .await;
            this.update(cx, |view, cx| {
                view.delay.plan.busy = false;
                match read {
                    Ok((plan, listed)) => {
                        let kept = pruned(&plan, &listed);
                        view.delay.plan.shown = Some((plan.clone(), listed));
                        view.make_plan_fields(cx);
                        if kept != plan {
                            view.persist_delay_plan(kept, cx);
                        }
                    }
                    Err(error) => {
                        view.delay.plan.problem = Some(fill(
                            Key::DelayPlanNotRead,
                            locale::language(cx),
                            &[("reason", error.to_string().as_str())],
                        ));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// New fields holding the minimum and each channel's delay.
    fn make_plan_fields(&mut self, cx: &mut Context<'_, Self>) {
        let Some((plan, channels)) = self.delay.plan.shown.clone() else {
            return;
        };
        let language = locale::language(cx);
        let make = |which: Which, label: String, value: StreamDelay, cx: &mut Context<'_, Self>| {
            let input = cx.new(|cx| {
                TextInput::plain("", label, FIELD_BYTES, cx).with_text(&value.seconds().to_string())
            });
            let event = cx.subscribe(
                &input,
                move |view, _, event: &TextInputEvent, cx| match event {
                    TextInputEvent::Changed => view.plan_typed(which, cx),
                    TextInputEvent::Submitted => view.save_plan_field(which, cx),
                    TextInputEvent::Cancelled => {}
                },
            );
            DelayField {
                input,
                problem: None,
                _event: event,
            }
        };
        let minimum = make(
            Which::Minimum,
            text(Key::DelayPlanMinimumLabel, language).to_owned(),
            plan.minimum,
            cx,
        );
        let mut fields = Vec::with_capacity(channels.len());
        for channel in &channels {
            let label = fill(
                Key::DelayPlanChannelLabel,
                language,
                &[("name", channel.name.as_str())],
            );
            let value = setting_of(&plan, channel.id).delay;
            fields.push((
                channel.id,
                make(Which::Channel(channel.id), label, value, cx),
            ));
        }
        self.delay.plan.minimum = Some(minimum);
        self.delay.plan.channels = fields;
        self.delay.plan.language = Some(language);
    }

    /// The language changed since the fields were made: rename them.
    fn rename_plan_fields(&mut self, language: Language, cx: &mut Context<'_, Self>) {
        if self
            .delay
            .plan
            .language
            .is_none_or(|named| named == language)
        {
            return;
        }
        self.delay.plan.language = Some(language);
        if let Some(minimum) = &self.delay.plan.minimum {
            let label = text(Key::DelayPlanMinimumLabel, language);
            minimum
                .input
                .update(cx, |input, cx| input.set_labels("", label, cx));
        }
        let renamed: Vec<_> = self
            .delay
            .plan
            .channels
            .iter()
            .map(|(id, field)| {
                (
                    field.input.clone(),
                    input_label(&self.delay.plan, *id, language),
                )
            })
            .collect();
        for (input, label) in renamed {
            input.update(cx, |input, cx| input.set_labels("", label, cx));
        }
    }

    /// The text of `which` changed: say at once whether it reads.
    fn plan_typed(&mut self, which: Which, cx: &mut Context<'_, Self>) {
        let Some(field) = self.delay.plan.field_mut(which) else {
            return;
        };
        let typed = field.input.read(cx).text().to_owned();
        field.problem = StreamDelay::parse_seconds(&typed).err();
        cx.notify();
    }

    /// Enter in `which`: save the delay it holds, when it reads as one.
    fn save_plan_field(&mut self, which: Which, cx: &mut Context<'_, Self>) {
        let Some((plan, _)) = self.delay.plan.shown.clone() else {
            return;
        };
        let Some(field) = self.delay.plan.field_mut(which) else {
            return;
        };
        let typed = field.input.read(cx).text().to_owned();
        let delay = match StreamDelay::parse_seconds(&typed) {
            Ok(delay) => delay,
            Err(error) => {
                field.problem = Some(error);
                cx.notify();
                return;
            }
        };
        field.problem = None;
        let next = match which {
            Which::Minimum => Some(DelayPlanPreferences {
                minimum: delay,
                ..plan.clone()
            }),
            Which::Channel(id) => with_setting(
                &plan,
                DestinationDelaySetting {
                    delay,
                    ..setting_of(&plan, id)
                },
            ),
        };
        match next {
            Some(next) if next != plan => self.propose_delay_plan(next, cx),
            Some(_) => cx.notify(),
            None => {
                self.delay.plan.problem =
                    Some(text(Key::DelayPlanTooMany, locale::language(cx)).to_owned());
                cx.notify();
            }
        }
    }

    /// The switch of `id` was pressed: allow it below the minimum, or not.
    fn toggle_plan_allow(&mut self, id: DestinationId, cx: &mut Context<'_, Self>) {
        let Some((plan, _)) = self.delay.plan.shown.clone() else {
            return;
        };
        let setting = setting_of(&plan, id);
        self.propose_plan_setting(
            &plan,
            DestinationDelaySetting {
                below_minimum_allowed: !setting.below_minimum_allowed,
                ..setting
            },
            cx,
        );
    }

    /// The switch of `id` was pressed: cover it with Competitive
    /// Protection, or leave it out. Back on what its platform says, it
    /// follows its platform again.
    fn toggle_plan_cover(&mut self, id: DestinationId, cx: &mut Context<'_, Self>) {
        let Some((plan, channels)) = self.delay.plan.shown.clone() else {
            return;
        };
        let Some(channel) = channels.iter().find(|channel| channel.id == id) else {
            return;
        };
        let cover = exposure(&plan, id, channel.exposure) == Exposure::Exempt;
        let by_platform = channel.exposure == Exposure::Public;
        self.propose_plan_setting(
            &plan,
            DestinationDelaySetting {
                protected: (cover != by_platform).then_some(cover),
                ..setting_of(&plan, id)
            },
            cx,
        );
    }

    /// Save `setting` in `plan`, asked first when it lowers a delay a lot.
    fn propose_plan_setting(
        &mut self,
        plan: &DelayPlanPreferences,
        setting: DestinationDelaySetting,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(next) = with_setting(plan, setting) {
            self.propose_delay_plan(next, cx);
        } else {
            self.delay.plan.problem =
                Some(text(Key::DelayPlanTooMany, locale::language(cx)).to_owned());
            cx.notify();
        }
    }

    /// Save `plan` on the background executor; one save at a time. What was
    /// saved elsewhere since the page read the plan stays (ADR-0420), and
    /// the quick control is told.
    fn persist_delay_plan(&mut self, plan: DelayPlanPreferences, cx: &mut Context<'_, Self>) {
        let Some((preferences, _)) = ports(cx) else {
            return;
        };
        if self.delay.plan.busy {
            return;
        }
        self.delay.plan.busy = true;
        cx.notify();
        let before = self.delay.plan.shown.as_ref().map(|(shown, _)| shown);
        let before = before.unwrap_or(&plan).clone();
        cx.spawn(async move |this, cx| {
            let edited = plan.clone();
            let result = cx
                .background_executor()
                .spawn(async move {
                    let now = preferences.delay_plan()?.unwrap_or_default();
                    let saving = now.with_edit(&before, &edited);
                    preferences.save_delay_plan(&saving).map(|()| saving)
                })
                .await;
            this.update(cx, |view, cx| {
                view.delay.plan.busy = false;
                match result {
                    Ok(saved) => {
                        view.delay.plan.problem = None;
                        let changed_elsewhere = saved != plan;
                        if let Some((shown, _)) = view.delay.plan.shown.as_mut() {
                            *shown = saved;
                        }
                        if changed_elsewhere {
                            view.make_plan_fields(cx);
                        }
                        note_saved(cx);
                    }
                    Err(error) => {
                        view.delay.plan.problem = Some(fill(
                            Key::DelayPlanNotSaved,
                            locale::language(cx),
                            &[("reason", error.to_string().as_str())],
                        ));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

/// The accessible name of `id`'s delay field.
fn input_label(row: &PlanRow, id: DestinationId, language: Language) -> String {
    let name = row
        .shown
        .as_ref()
        .and_then(|(_, channels)| channels.iter().find(|channel| channel.id == id))
        .map_or("", |channel| channel.name.as_str());
    fill(Key::DelayPlanChannelLabel, language, &[("name", name)])
}

#[cfg(test)]
mod tests;
