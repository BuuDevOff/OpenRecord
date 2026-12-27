//! The sources kept live past Instant Delay, on the Instant Delay page
//! (`TASK.md` 17.9b, 17.10b; ADR-0243, ADR-0302): a switch for each input
//! and each bus of the audio routing, and one for each channel that hears
//! them.
//!
//! Keeping a source live is asked first, every time: the question lists
//! each input that would be heard without the delay, microphones first and
//! named as such. The answer is kept with the inputs it was given for;
//! when the choice means other inputs since (a bus gained one, the routing
//! was replaced), the section says that nothing is kept live and asks
//! again. The Competitive profile keeps every source delayed: the section
//! says so and offers nothing.
//!
//! The next Go Live uses the choice; a stream already running keeps its
//! mixes.
//!
//! The routing is read on the background executor, never while the page
//! draws: its service can wait for an audio device that opens (ADR-0151).
//! The section shows, and edits, the routing it read last, and reads it
//! again when a draw finds that its revision moved (ADR-0186).

use crate::views::settings::page::{section_title, settings_panel};
use std::sync::Arc;

use gpui::{div, prelude::*, App, Context, Div, FontWeight, Role, SharedString, Toggled};
use openrecord_application::ports::preferences::{DelayLivePreferences, PreferencesStore};
use openrecord_application::services::audio_routing::AudioRoutingService;
use openrecord_application::services::delay_live_audio::KeptLive;
use openrecord_domain::audio_routing::{BusKind, InputId, RoutingDocument};
use openrecord_domain::ids::DestinationId;

use super::super::page::{error_note, note};
use super::super::SettingsView;
use crate::components::{button, toggle, ButtonKind, SWITCH_RADIUS};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::Palette;
use crate::tokens::{px, radius, spacing};

/// The focus handles of the inputs' switches, by input.
pub(super) const INPUT: &str = "delay-live-input";
/// Of the buses' switches, by bus.
pub(super) const BUS: &str = "delay-live-bus";
/// Of the channels' switches, by channel.
pub(super) const CHANNEL: &str = "delay-live-channel";
/// Of the question's answers: keep delayed, then keep live.
pub(super) const ANSWER: &str = "delay-live-answer";
/// Of the button that asks an outdated question again.
pub(super) const ASK_AGAIN: &str = "delay-live-ask";

/// The section's state.
#[derive(Debug, Default)]
pub(super) struct LiveRow {
    /// The choice as last read or saved; `None` until the first answer.
    shown: Option<DelayLivePreferences>,
    /// A read or a save is in flight.
    busy: bool,
    /// Why the last read or save failed.
    problem: Option<String>,
    /// A choice that keeps more live, waiting for the user's answer.
    pending: Option<DelayLivePreferences>,
    /// The routing as last read, and its revision just before.
    routing: Option<(u64, RoutingDocument)>,
    /// The routing is being read.
    reading_routing: bool,
}

impl LiveRow {
    /// The page is left: a question it asked is dropped.
    pub(super) fn leave(&mut self) {
        self.pending = None;
        self.problem = None;
        self.shown = None;
    }

    /// The routing as last read.
    fn document(&self) -> Option<RoutingDocument> {
        self.routing.as_ref().map(|(_, document)| document.clone())
    }

    #[cfg(test)]
    pub(super) fn is_asking(&self) -> bool {
        self.pending.is_some()
    }
}

/// The names of the inputs `choice` keeps live in `document`, microphones
/// first and named as such; empty when it names something the routing no
/// longer has.
pub(super) fn heard_live(
    choice: &DelayLivePreferences,
    document: &RoutingDocument,
    language: Language,
) -> Vec<String> {
    let Ok(warning) = choice.choice().warning(document) else {
        return Vec::new();
    };
    let named = |input: &InputId| {
        document
            .inputs
            .iter()
            .find(|known| known.id == *input)
            .map(|known| known.name.clone())
    };
    let microphones = warning.microphones();
    microphones
        .iter()
        .filter_map(named)
        .map(|name| {
            fill(
                Key::DelayLiveMicrophone,
                language,
                &[("name", name.as_str())],
            )
        })
        .chain(warning.inputs().difference(microphones).filter_map(named))
        .collect()
}

/// `choice` without the sources `document` no longer has.
fn known(choice: &DelayLivePreferences, document: &RoutingDocument) -> DelayLivePreferences {
    let mut known = choice.clone();
    known.kept.retain(|kept| match kept {
        KeptLive::Input(id) => document.inputs.iter().any(|input| input.id == *id),
        KeptLive::Bus(id) => document.buses.iter().any(|bus| bus.id == *id),
    });
    known
}

/// Whether the user's answer still covers what `choice` keeps live.
fn answered(choice: &DelayLivePreferences, document: &RoutingDocument) -> bool {
    choice.choice().warning(document).is_ok_and(|warning| {
        warning.inputs().is_empty() || warning.answered(document, &choice.warned).is_some()
    })
}

/// The preferences and the routing's service, whose document is only read
/// off the UI thread.
fn ports(cx: &App) -> Option<(Arc<dyn PreferencesStore>, Arc<AudioRoutingService>)> {
    let services = cx.try_global::<UiServices>()?;
    let routing = services.audio.routing.as_ref()?;
    Some((Arc::clone(&services.preferences), Arc::clone(routing)))
}

impl SettingsView {
    /// The sources kept live, or why none may be.
    pub(super) fn delay_live_section(
        &mut self,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let (_, routing) = ports(cx)?;
        let row = &self.delay.live;
        let read = row.routing.as_ref().map(|(revision, _)| *revision);
        if read != Some(routing.revision()) && !row.reading_routing {
            self.read_live_routing(routing, cx);
        }
        let row = &self.delay.live;
        if row.shown.is_none() && !row.busy && row.problem.is_none() {
            self.read_delay_live(cx);
        }
        let language = locale::language(cx);
        let panel = settings_panel(palette).child(section_title(
            text(Key::DelayLiveSection, language),
            None,
            palette,
        ));
        if self.delay.policy.keeps_all_delayed() {
            return Some(panel.child(note(text(Key::DelayLiveCompetitive, language), palette)));
        }
        let panel = panel.child(note(text(Key::DelayLiveHelp, language), palette));
        let problem = self
            .delay
            .live
            .problem
            .clone()
            .map(|reason| error_note("delay-live-problem", reason, palette));
        let (Some(shown), Some(document)) =
            (self.delay.live.shown.clone(), self.delay.live.document())
        else {
            return Some(
                panel
                    .children(problem)
                    .child(note(text(Key::DelayReading, language), palette)),
            );
        };
        let mut panel = panel;
        for input in &document.inputs {
            let name = if input.kind.is_capture() {
                fill(
                    Key::DelayLiveMicrophone,
                    language,
                    &[("name", input.name.as_str())],
                )
            } else {
                input.name.clone()
            };
            panel = panel.child(self.kept_live_switch(
                (INPUT, input.id.get()),
                &name,
                KeptLive::Input(input.id),
                &shown,
                palette,
                cx,
            ));
        }
        // The Master bus and the Monitor buses hear everything or nothing
        // a stream carries: a source is chosen by its own bus.
        for bus in document
            .buses
            .iter()
            .filter(|bus| !matches!(bus.kind, BusKind::Master | BusKind::Monitor))
        {
            let name = fill(Key::DelayLiveBus, language, &[("name", bus.name.as_str())]);
            panel = panel.child(self.kept_live_switch(
                (BUS, bus.id.get()),
                &name,
                KeptLive::Bus(bus.id),
                &shown,
                palette,
                cx,
            ));
        }
        if !shown.kept.is_empty() {
            panel = panel.children(self.kept_live_channels(&shown, language, palette, cx));
        }
        if let Some(pending) = self.delay.live.pending.clone() {
            panel =
                panel.child(self.kept_live_question(&pending, &document, language, palette, cx));
        } else if !answered(&known(&shown, &document), &document) {
            panel = panel.child(self.kept_live_outdated(language, palette, cx));
        }
        Some(panel.children(problem))
    }

    /// The switch that keeps `source`, named `name`, live.
    fn kept_live_switch(
        &mut self,
        (kind, id): (&'static str, u64),
        name: &str,
        source: KeptLive,
        shown: &DelayLivePreferences,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let on = shown.kept.contains(&source);
        let label = fill(Key::DelayLiveKeep, locale::language(cx), &[("name", name)]);
        self.delay_live_row((kind, id), name, label, on, palette, cx, move |view, cx| {
            view.toggle_kept_live(source, cx);
        })
    }

    /// A row named `name` with a switch read as `label`.
    #[allow(clippy::too_many_arguments)] // one row, each part named
    pub(super) fn delay_live_row(
        &mut self,
        (kind, id): (&'static str, u64),
        name: &str,
        label: String,
        on: bool,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
        press: impl Fn(&mut Self, &mut Context<'_, Self>) + 'static,
    ) -> Div {
        let focus = self.focus.get(kind, id, cx);
        let switch = self
            .focusable(
                toggle((kind, id), on, palette)
                    .role(Role::Switch)
                    .aria_label(SharedString::from(label))
                    .aria_toggled(if on { Toggled::True } else { Toggled::False }),
                &focus,
                SWITCH_RADIUS,
                palette,
            )
            .on_click(cx.listener(move |view, _, _, cx| press(view, cx)));
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(spacing::L))
            .child(div().flex_1().min_w_0().child(name.to_owned()))
            .child(switch)
    }

    /// Which channels hear the kept sources live.
    fn kept_live_channels(
        &mut self,
        shown: &DelayLivePreferences,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let channels = self.delay.plan.channel_names();
        if channels.is_empty() {
            return None;
        }
        let mut list = div().flex().flex_col().gap(px(spacing::S)).child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .child(text(Key::DelayLiveChannels, language)),
        );
        for (id, name) in channels {
            let on = shown
                .channels
                .as_ref()
                .is_none_or(|chosen| chosen.contains(&id));
            let label = fill(Key::DelayLiveChannel, language, &[("name", name.as_str())]);
            list = list.child(self.delay_live_row(
                (CHANNEL, id.get()),
                &name,
                label,
                on,
                palette,
                cx,
                move |view, cx| view.toggle_live_channel(id, cx),
            ));
        }
        Some(list)
    }

    /// The privacy question before `pending`: every input heard without
    /// the delay, then Keep delayed and Keep live.
    fn kept_live_question(
        &mut self,
        pending: &DelayLivePreferences,
        document: &RoutingDocument,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let inputs = heard_live(pending, document, language).join(", ");
        let question = fill(
            Key::DelayLiveQuestion,
            language,
            &[("inputs", inputs.as_str())],
        );
        let mut answers = div().flex().flex_wrap().gap(px(spacing::S));
        for (index, key, kind) in [
            (0_u64, Key::DelayLiveKeepDelayed, ButtonKind::Primary),
            (1, Key::DelayLiveKeepLive, ButtonKind::Danger),
        ] {
            let focus = self.focus.get(ANSWER, index, cx);
            answers = answers.child(
                self.focusable(
                    button((ANSWER, index), text(key, language), kind, false, palette),
                    &focus,
                    radius::MD,
                    palette,
                )
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.answer_kept_live(index == 1, cx);
                })),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .child(
                error_note("delay-live-question", question.clone(), palette).aria_label(question),
            )
            .child(answers)
    }

    /// What is said when the answer no longer covers the choice.
    fn kept_live_outdated(
        &mut self,
        language: Language,
        palette: &Palette,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let said = text(Key::DelayLiveOutdated, language);
        let focus = self.focus.get(ASK_AGAIN, 0, cx);
        let ask = self
            .focusable(
                button(
                    ASK_AGAIN,
                    text(Key::DelayLiveAskAgain, language),
                    ButtonKind::Secondary,
                    false,
                    palette,
                ),
                &focus,
                radius::MD,
                palette,
            )
            .on_click(cx.listener(|view, _, _, cx| view.ask_kept_live_again(cx)));
        div()
            .flex()
            .flex_col()
            .gap(px(spacing::S))
            .child(error_note("delay-live-outdated", said, palette).aria_label(said))
            .child(div().flex().child(ask))
    }

    /// Keep `source` live, or not. More kept live is asked first; less is
    /// saved at once, with the answer cut down to what stays.
    fn toggle_kept_live(&mut self, source: KeptLive, cx: &mut Context<'_, Self>) {
        let (Some(document), Some(shown)) =
            (self.delay.live.document(), self.delay.live.shown.clone())
        else {
            return;
        };
        let mut next = known(&shown, &document);
        if next.kept.contains(&source) {
            next.kept.retain(|kept| *kept != source);
        } else {
            next.kept.push(source);
        }
        self.propose_kept_live(next, &document, cx);
    }

    /// Let `channel` hear the kept sources live, or not.
    fn toggle_live_channel(&mut self, channel: DestinationId, cx: &mut Context<'_, Self>) {
        let (Some(document), Some(shown)) =
            (self.delay.live.document(), self.delay.live.shown.clone())
        else {
            return;
        };
        let every: Vec<DestinationId> = self
            .delay
            .plan
            .channel_names()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        let mut chosen = shown.channels.clone().unwrap_or_else(|| every.clone());
        if chosen.contains(&channel) {
            chosen.retain(|id| *id != channel);
        } else {
            chosen.push(channel);
        }
        let all = every.iter().all(|id| chosen.contains(id));
        let next = DelayLivePreferences {
            channels: (!all).then_some(chosen),
            ..known(&shown, &document)
        };
        self.propose_kept_live(next, &document, cx);
    }

    /// Save `next` when the answer the user gave covers it, or ask.
    fn propose_kept_live(
        &mut self,
        mut next: DelayLivePreferences,
        document: &RoutingDocument,
        cx: &mut Context<'_, Self>,
    ) {
        let Ok(warning) = next.choice().warning(document) else {
            return;
        };
        let listed = warning.listed(document);
        let covered = listed.iter().all(|input| next.warned.contains(input));
        if covered {
            next.warned = listed;
            self.delay.live.pending = None;
            self.persist_delay_live(next, cx);
        } else {
            self.delay.live.pending = Some(next);
            self.pending_focus = Some(self.focus.get(ANSWER, 0, cx));
        }
        cx.notify();
    }

    /// The user's answer: keep the sources live, or leave the choice as
    /// saved.
    fn answer_kept_live(&mut self, live: bool, cx: &mut Context<'_, Self>) {
        let Some(mut pending) = self.delay.live.pending.take() else {
            return;
        };
        if live {
            // The routing the question named its inputs from.
            if let Some(document) = self.delay.live.document() {
                if let Ok(warning) = pending.choice().warning(&document) {
                    pending.warned = warning.listed(&document);
                    self.persist_delay_live(pending, cx);
                }
            }
        }
        cx.notify();
    }

    /// Ask the question again for the choice saved.
    fn ask_kept_live_again(&mut self, cx: &mut Context<'_, Self>) {
        let (Some(document), Some(shown)) =
            (self.delay.live.document(), self.delay.live.shown.clone())
        else {
            return;
        };
        self.delay.live.pending = Some(known(&shown, &document));
        self.pending_focus = Some(self.focus.get(ANSWER, 0, cx));
        cx.notify();
    }

    /// Read the routing on the background executor.
    fn read_live_routing(&mut self, routing: Arc<AudioRoutingService>, cx: &mut Context<'_, Self>) {
        self.delay.live.reading_routing = true;
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move {
                    // Before the document: a change in between is read again.
                    let revision = routing.revision();
                    (revision, routing.document())
                })
                .await;
            this.update(cx, |view, cx| {
                view.delay.live.reading_routing = false;
                view.delay.live.routing = Some(read);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Read the choice on the background executor.
    fn read_delay_live(&mut self, cx: &mut Context<'_, Self>) {
        let Some((preferences, _)) = ports(cx) else {
            return;
        };
        self.delay.live.busy = true;
        cx.spawn(async move |this, cx| {
            let read = cx
                .background_executor()
                .spawn(async move { preferences.delay_live() })
                .await;
            this.update(cx, |view, cx| {
                view.delay.live.busy = false;
                match read {
                    Ok(live) => view.delay.live.shown = Some(live.unwrap_or_default()),
                    Err(error) => {
                        view.delay.live.problem = Some(fill(
                            Key::DelayLiveNotRead,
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

    /// Save `live` on the background executor; one save at a time.
    fn persist_delay_live(&mut self, live: DelayLivePreferences, cx: &mut Context<'_, Self>) {
        let Some((preferences, _)) = ports(cx) else {
            return;
        };
        if self.delay.live.busy {
            return;
        }
        self.delay.live.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let saving = live.clone();
            let result = cx
                .background_executor()
                .spawn(async move { preferences.save_delay_live(&saving) })
                .await;
            this.update(cx, |view, cx| {
                view.delay.live.busy = false;
                match result {
                    Ok(()) => {
                        view.delay.live.problem = None;
                        view.delay.live.shown = Some(live);
                    }
                    Err(error) => {
                        view.delay.live.problem = Some(fill(
                            Key::DelayLiveNotSaved,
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

#[cfg(test)]
mod tests;
