//! The state of the Instant Delay panel (`TASK.md` 17.12b, ADR-0420): what
//! the delay chosen is for, the delay being chosen, and what the panel says.
//!
//! Looking changes nothing: choosing all the channels, or one of them, only
//! shows their delay. A press on a common delay sends it, a drag of the
//! slider sends once, when it is released, and what the keyboard chooses or
//! types is sent by Enter; until then it is a draft, and the panel says so.
//! Escape, or leaving the control, puts back the delay in force.

use gpui::{
    actions, prelude::*, Context, Entity, FocusHandle, Focusable, KeyBinding, ScrollHandle,
    Subscription, Window,
};
use openrecord_application::ports::instant_delay::{ChannelDelayReadout, DelayCommand};
use openrecord_application::services::delay_multistream::MinimumNote;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::delay::state::{OutputState, StorageHealth};
use openrecord_domain::stream::delay::StreamDelay;

use super::words::{destination_notes, floor, runs_delayed};
use super::{Ask, Channel, QuickDelay};
use crate::components::{FieldState, TextInput, TextInputEvent};
use crate::locale::{self, fill, text, Key, Language};
use crate::views::settings::DelayScale;

actions!(
    instant_delay_panel,
    [
        /// Put back the delay being chosen, or close the Instant Delay panel.
        CloseDelayPanel,
    ]
);

/// Key context of the panel; deeper than Production's, so Escape is the
/// panel's first.
pub(super) const KEY_CONTEXT: &str = "InstantDelayPanel";

/// The common delays, in seconds.
pub(super) const COMMON: [u32; 5] = [0, 15, 30, 60, 300];

/// Most bytes the field takes.
const FIELD_BYTES: usize = 8;

/// The panel's Tab stops beside its field and its buttons drawn once.
pub(super) struct PanelFocus {
    /// The panel itself, not a Tab stop: tells whether the focus is inside.
    pub(super) root: FocusHandle,
    pub(super) slider: FocusHandle,
    pub(super) common: FocusHandle,
    pub(super) target: FocusHandle,
    pub(super) channels: FocusHandle,
    pub(super) entries: FocusHandle,
    /// The safe answer to a question.
    pub(super) keep: FocusHandle,
}

/// Whether the panel is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Opened {
    No,
    /// By the user.
    Asked,
    /// By itself, on a question or a refusal: it closes with them.
    Raised,
}

/// A delay being chosen, not in force yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Draft {
    delay: StreamDelay,
    /// The arrows chose it among the common delays.
    common: bool,
    /// It was sent, and its answer is not here yet.
    sent: bool,
}

/// The panel's own state; see the module documentation.
#[allow(clippy::struct_excessive_bools)] // each changes apart from the others
pub(super) struct Panel {
    opened: Opened,
    /// The delay chosen is for one channel, rather than for all.
    pub(super) apart: bool,
    /// The channel chosen.
    pub(super) chosen: Option<DestinationId>,
    pub(super) draft: Option<Draft>,
    /// The pointer holds the slider.
    pub(super) sliding: bool,
    pub(super) field: Entity<TextInput>,
    /// What the field was last filled with, to tell typing apart.
    written: String,
    /// The field holds something that is not a delay.
    pub(super) invalid: bool,
    /// The last part is unfolded.
    pub(super) more: bool,
    /// The entry of the last part the keyboard is on.
    pub(super) highlighted: usize,
    /// How many times the readout was read while the panel was open.
    pub(super) polls: u32,
    pub(super) focus: PanelFocus,
    pub(super) scroll: ScrollHandle,
    /// The focus leaving the controls that draft, watched from the first
    /// render on, which has the window.
    leaving: Vec<Subscription>,
}

impl Panel {
    /// A closed panel, and what listens to its field.
    pub(super) fn new(cx: &mut Context<'_, QuickDelay>) -> (Self, Subscription) {
        cx.bind_keys([KeyBinding::new(
            "escape",
            CloseDelayPanel,
            Some(KEY_CONTEXT),
        )]);
        let name = text(Key::DelayPanelField, locale::language(cx));
        let field = cx.new(|cx| TextInput::plain("", name, FIELD_BYTES, cx));
        let typed = cx.subscribe(&field, |control, _, event: &TextInputEvent, cx| {
            match event {
                TextInputEvent::Changed => control.typed(cx),
                TextInputEvent::Submitted => control.submit_field(cx),
                // The panel's own Escape comes first.
                TextInputEvent::Cancelled => {}
            }
        });
        let stop = || cx.focus_handle().tab_stop(true);
        let panel = Self {
            opened: Opened::No,
            apart: false,
            chosen: None,
            draft: None,
            sliding: false,
            field,
            written: String::new(),
            invalid: false,
            more: false,
            highlighted: 0,
            polls: 0,
            focus: PanelFocus {
                root: cx.focus_handle(),
                slider: stop(),
                common: stop(),
                target: stop(),
                channels: stop(),
                entries: stop(),
                keep: stop(),
            },
            scroll: ScrollHandle::new(),
            leaving: Vec::new(),
        };
        (panel, typed)
    }

    pub(super) const fn is_open(&self) -> bool {
        !matches!(self.opened, Opened::No)
    }

    /// Whether it opened itself.
    pub(super) const fn is_raised(&self) -> bool {
        matches!(self.opened, Opened::Raised)
    }

    /// The commands on their way are answered: what was sent is over.
    pub(super) fn answered(&mut self) {
        self.draft = self.draft.filter(|draft| !draft.sent);
    }

    /// The user chose in it: it stays.
    const fn used(&mut self) {
        if self.is_raised() {
            self.opened = Opened::Asked;
        }
    }

    /// The delay chosen and not sent.
    fn unsent(&self) -> Option<StreamDelay> {
        self.draft
            .filter(|draft| !draft.sent)
            .map(|draft| draft.delay)
    }

    /// Close it and forget what was being chosen.
    pub(super) fn shut(&mut self) {
        self.opened = Opened::No;
        self.more = false;
        self.sliding = false;
        self.draft = None;
        self.invalid = false;
    }
}

impl QuickDelay {
    // ----- opening and closing --------------------------------------------

    /// The button was pressed.
    pub(super) fn toggle_panel(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.panel.is_open() {
            self.close_panel(window, cx);
            return;
        }
        self.notice = None;
        self.panel.opened = Opened::Asked;
        self.panel.apart = self.separate();
        // Drawn at the next frame: it takes the keys then.
        self.pending_focus = Some(self.panel.focus.common.clone());
        self.load_settings(cx);
        self.sync(cx);
    }

    /// Open the panel on a question or a refusal, or show it there when it
    /// is open.
    pub(super) fn open_on_answer(&mut self, cx: &mut Context<'_, Self>) {
        if !self.panel.is_open() {
            self.panel.opened = Opened::Raised;
            self.panel.apart = self.separate();
            self.pending_focus = Some(self.panel.focus.common.clone());
            self.load_settings(cx);
        }
        if self.question.is_some() {
            self.pending_focus = Some(self.panel.focus.keep.clone());
        }
        self.sync(cx);
    }

    /// Close the panel; the button takes the focus back when it was inside.
    pub(super) fn close_panel(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.panel.is_open() {
            return;
        }
        self.panel.shut();
        self.question = None;
        if self.panel.focus.root.contains_focused(window, cx) || self.pending_focus.take().is_some()
        {
            self.button.focus(window, cx);
        }
        self.sync(cx);
    }

    /// Escape: keep the delay in a question, put back the delay being
    /// chosen, or close the panel.
    pub(super) fn escape(
        &mut self,
        _: &CloseDelayPanel,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.question.is_some() {
            self.keep(window, cx);
        } else if self.is_drafting(cx) {
            self.put_back(cx);
        } else {
            self.close_panel(window, cx);
        }
    }

    // ----- questions ------------------------------------------------------

    /// Keep the delay: the question is over.
    pub(super) fn keep(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.end_question(window, cx);
    }

    /// Lower it, as asked.
    pub(super) fn lower(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(question) = self.question {
            self.end_question(window, cx);
            self.send(question.ask, true, cx);
        }
    }

    fn end_question(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.panel.is_raised() {
            self.close_panel(window, cx);
        } else {
            self.question = None;
            self.pending_focus = Some(self.panel.focus.common.clone());
            self.sync(cx);
        }
    }

    // ----- the delay ------------------------------------------------------

    /// The delay asked of the channel chosen, or of all of them: the
    /// longest while each has its own.
    pub(super) fn in_force(&self) -> StreamDelay {
        if let Some((_, delay)) = self.one() {
            return delay.asked;
        }
        let channels = &self.delays.channels;
        if self.delays.separate {
            return channels
                .iter()
                .map(|delay| delay.asked)
                .max()
                .unwrap_or_default();
        }
        channels
            .iter()
            .find(|delay| delay.in_stream)
            .or_else(|| channels.iter().find(|delay| delay.enabled))
            .or_else(|| channels.first())
            .map_or(self.readout.target, |delay| delay.asked)
    }

    /// The delay the panel shows: the one being chosen, or in force.
    pub(super) fn value(&self) -> StreamDelay {
        self.panel
            .draft
            .map_or_else(|| self.in_force(), |draft| draft.delay)
    }

    /// The place among the [`COMMON`] delays of the one in force, sent, or
    /// chosen there with the arrows; past the last when it is none of them,
    /// or when choosing it again does something: it ends an emergency or the
    /// separate delays, or makes a lost file again. One typed, or on the
    /// slider, has no place: the option at it can still be pressed.
    pub(super) fn common_place(&self) -> usize {
        let state = self.readout.state;
        let again = self.holding
            || state.storage != StorageHealth::Healthy
            || state.output == OutputState::Failed
            || (self.separate() && self.one().is_none());
        let shown = match self.panel.draft {
            Some(draft) if draft.sent || draft.common => Some(draft.delay.seconds()),
            _ if again => None,
            _ => Some(self.in_force().seconds()),
        };
        COMMON
            .iter()
            .position(|seconds| Some(*seconds) == shown)
            .unwrap_or(COMMON.len())
    }

    /// Send `delay` to what the panel is for.
    pub(super) fn apply(&mut self, delay: StreamDelay, cx: &mut Context<'_, Self>) {
        let ask = self
            .one()
            .map_or(Ask::All(DelayCommand::Target(delay)), |(channel, _)| {
                Ask::Channel(channel.id, delay)
            });
        self.panel.used();
        self.panel.invalid = false;
        self.panel.draft = Some(Draft {
            delay,
            common: false,
            sent: true,
        });
        self.send(ask, false, cx);
        self.fill_field(cx);
    }

    /// Return to live, or Emergency protection: for all the channels.
    pub(super) fn command_all(&mut self, command: DelayCommand, cx: &mut Context<'_, Self>) {
        self.panel.used();
        self.put_back(cx);
        self.send(Ask::All(command), false, cx);
    }

    /// Show `delay` without sending it.
    pub(super) fn draft(&mut self, delay: StreamDelay, cx: &mut Context<'_, Self>) {
        self.panel.draft = Some(Draft {
            delay,
            common: false,
            sent: false,
        });
        self.panel.invalid = false;
        self.fill_field(cx);
        cx.notify();
    }

    /// The pointer pressed the slider: what was typed, or chosen with the
    /// keys, is not what it chooses.
    pub(super) fn hold(&mut self, cx: &mut Context<'_, Self>) {
        self.put_back(cx);
        self.panel.sliding = true;
    }

    /// A press on the common delay the arrows chose, which the control does
    /// not tell as a change: send it.
    pub(super) fn press_common(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(delay) = self.panel.unsent() {
            self.apply(delay, cx);
        }
    }

    /// The pointer let the slider go: send where it left it, once.
    pub(super) fn release(&mut self, cx: &mut Context<'_, Self>) {
        if std::mem::take(&mut self.panel.sliding) {
            if let Some(delay) = self.panel.unsent() {
                self.apply(delay, cx);
            }
        }
    }

    /// A key on the slider or on the common delays: the arrows choose,
    /// Enter sends what they chose. `true` when it was used.
    pub(super) fn choose_by_key(
        &mut self,
        key: &str,
        common: bool,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if key == "enter" {
            if let Some(delay) = self.panel.unsent() {
                self.apply(delay, cx);
            }
            return true;
        }
        let now = self.value();
        let next = if common {
            common_for_key(now, key)
        } else {
            DelayScale::Stops.step_for_key(now, key)
        };
        let Some(next) = next else {
            return false;
        };
        if next != now {
            self.draft(next, cx);
            if let Some(draft) = &mut self.panel.draft {
                draft.common = common;
            }
        }
        true
    }

    // ----- the field ------------------------------------------------------

    fn is_typing(&self, cx: &Context<'_, Self>) -> bool {
        self.panel.field.read(cx).text() != self.panel.written
    }

    /// Whether a delay is being chosen and was not sent.
    pub(super) fn is_drafting(&self, cx: &Context<'_, Self>) -> bool {
        self.is_typing(cx) || self.panel.unsent().is_some()
    }

    /// The text of the field changed: the panel shows the delay it reads as.
    fn typed(&mut self, cx: &mut Context<'_, Self>) {
        let typed = self.panel.field.read(cx).text().trim().to_owned();
        let read = StreamDelay::parse_seconds(&typed);
        self.panel.invalid = read.is_err() && !typed.is_empty();
        self.panel.draft = read.ok().map(|delay| Draft {
            delay,
            common: false,
            sent: false,
        });
        self.mark_field(cx);
        cx.notify();
    }

    fn submit_field(&mut self, cx: &mut Context<'_, Self>) {
        let read = StreamDelay::parse_seconds(self.panel.field.read(cx).text().trim());
        if let Ok(delay) = read {
            // Enter in a field nobody typed in sends nothing.
            if self.panel.unsent().is_some() {
                self.apply(delay, cx);
            }
        } else {
            self.panel.invalid = true;
            self.mark_field(cx);
            cx.notify();
        }
    }

    fn mark_field(&self, cx: &mut Context<'_, Self>) {
        let state = if self.panel.invalid {
            FieldState::Invalid
        } else {
            FieldState::Normal
        };
        self.panel
            .field
            .update(cx, |field, cx| field.set_state(state, cx));
    }

    /// Have the field show the delay the panel shows, whatever it holds.
    fn fill_field(&mut self, cx: &mut Context<'_, Self>) {
        self.panel.written = self.value().seconds().to_string();
        let written = self.panel.written.clone();
        self.panel
            .field
            .update(cx, |field, cx| field.set_text(&written, cx));
        self.mark_field(cx);
    }

    /// Forget the delay being chosen.
    pub(super) fn put_back(&mut self, cx: &mut Context<'_, Self>) {
        self.panel.draft = None;
        self.panel.sliding = false;
        self.panel.invalid = false;
        self.fill_field(cx);
        cx.notify();
    }

    /// The delay, the channels or the panel changed: fill the field, unless
    /// the user is typing in it.
    pub(super) fn sync(&mut self, cx: &mut Context<'_, Self>) {
        if !self.panel.is_open() || !self.is_typing(cx) {
            self.fill_field(cx);
        }
        cx.notify();
    }

    pub(super) fn relabel(&mut self, cx: &mut Context<'_, Self>) {
        let name = text(Key::DelayPanelField, locale::language(cx));
        self.panel
            .field
            .update(cx, |field, cx| field.set_labels("", name, cx));
        cx.notify();
    }

    /// Watch the focus leaving the field, the slider and the common delays:
    /// what they had not sent is put back.
    pub(super) fn wire_panel(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.panel.leaving.is_empty() {
            return;
        }
        let field = self.panel.field.focus_handle(cx);
        for focus in [
            field,
            self.panel.focus.slider.clone(),
            self.panel.focus.common.clone(),
        ] {
            let left = cx.on_focus_out(&focus, window, |control, _, _, cx| {
                if control.is_drafting(cx) && !control.panel.sliding {
                    control.put_back(cx);
                }
            });
            self.panel.leaving.push(left);
        }
    }

    // ----- what it says ---------------------------------------------------

    /// The line under the controls, and whether it is a problem.
    pub(super) fn said(&self, language: Language) -> (String, bool) {
        let say = |key| (text(key, language).to_owned(), false);
        let delay = self.words_of(self.value(), language);
        if self.panel.invalid {
            return (text(Key::DelaySecondsHelp, language).to_owned(), true);
        }
        if self.panel.sliding {
            return say(Key::DelayPanelRelease);
        }
        if self.panel.unsent().is_some() {
            return (
                fill(Key::DelayPanelEnter, language, &[("delay", &delay)]),
                false,
            );
        }
        if self.panel.draft.is_some() {
            return say(Key::DelayPanelSending);
        }
        if let Some((channel, readout)) = self.one() {
            return (self.said_of(channel, readout, language), false);
        }
        let output = self.readout.state.output;
        let stopped = self.holding || output == OutputState::Failed;
        if self.separate() && !stopped {
            return say(Key::DelayPanelEach);
        }
        if stopped || runs_delayed(output) {
            let shown = self.shown(language);
            return (format!("{}. {}.", shown.words, shown.detail), false);
        }
        let raised = self.listed().iter().find_map(|(_, one)| match one.minimum {
            Some(MinimumNote::Raised { minimum }) => Some(minimum),
            _ => None,
        });
        // One channel raised, all of them are.
        let played = raised.unwrap_or_else(|| self.value());
        let mut said = if played.is_off() {
            text(Key::DelayPanelAllLive, language).to_owned()
        } else {
            let delay = self.words_of(played, language);
            fill(Key::DelayPanelAllDelay, language, &[("delay", &delay)])
        };
        if let Some(minimum) = raised {
            self.push_minimum(&mut said, Key::DelayPanelRaised, minimum, language);
        }
        (said, false)
    }

    /// What one channel plays, or will.
    fn said_of(
        &self,
        channel: &Channel,
        readout: &ChannelDelayReadout,
        language: Language,
    ) -> String {
        let name = channel.full_name(language);
        let (played, current, output) = self.played(readout);
        let delay = self.words_of(played, language);
        let now = self.words_of(floor(current), language);
        let live = self.delays.channels.iter().any(|one| one.in_stream);
        let key = match output {
            _ if live && !readout.in_stream => Key::DelayPanelNotInStream,
            _ if !readout.in_stream && played.is_off() => Key::DelayPanelOneLive,
            _ if !readout.in_stream => Key::DelayPanelOneDelay,
            OutputState::Failed => Key::DelayPanelSuspended,
            OutputState::Disabled => Key::DelayPanelLiveNow,
            _ if floor(current) == played => Key::DelayPanelPlays,
            _ => Key::DelayPanelGoing,
        };
        let mut said = fill(
            key,
            language,
            &[("name", &name), ("delay", &delay), ("current", &now)],
        );
        match readout.minimum {
            Some(MinimumNote::Raised { minimum }) => {
                self.push_minimum(&mut said, Key::DelayPanelRaised, minimum, language);
            }
            Some(MinimumNote::BelowMinimum { minimum }) => {
                self.push_minimum(&mut said, Key::DelayPanelBelow, minimum, language);
            }
            None => {}
        }
        said
    }

    fn push_minimum(&self, said: &mut String, key: Key, minimum: StreamDelay, language: Language) {
        let minimum = self.words_of(minimum, language);
        said.push(' ');
        said.push_str(&fill(key, language, &[("delay", &minimum)]));
    }

    /// The delay `readout`'s channel plays, how far behind it is and its
    /// output, as polled while it streams.
    pub(super) fn played(
        &self,
        readout: &ChannelDelayReadout,
    ) -> (StreamDelay, std::time::Duration, OutputState) {
        self.destinations
            .iter()
            .find(|lane| readout.in_stream && lane.destination == readout.destination)
            .map_or((readout.played, readout.current, readout.output), |lane| {
                (lane.target, lane.current, lane.output)
            })
    }

    /// What there is to know of the running stream's channels.
    pub(super) fn notes(&self, language: Language) -> Vec<String> {
        destination_notes(&self.destinations, self.live, language)
    }

    /// `delay` as the user reads delays.
    pub(super) fn words_of(&self, delay: StreamDelay, language: Language) -> String {
        super::words::delay_text(delay, self.settings.unit, language)
    }

    /// The question asked, in words.
    pub(super) fn question_text(&self, language: Language) -> Option<String> {
        let question = self.question?;
        let delay = self.words_of(question.to, language);
        Some(match question.ask {
            Ask::All(_) => fill(Key::DelayQuickQuestion, language, &[("delay", &delay)]),
            Ask::Channel(id, _) => {
                let known = self.channels.as_deref().unwrap_or_default();
                let name = known
                    .iter()
                    .find(|channel| channel.id == id)
                    .map_or_else(String::new, |channel| channel.full_name(language));
                fill(
                    Key::DelayPanelQuestion,
                    language,
                    &[("name", &name), ("delay", &delay)],
                )
            }
        })
    }
}

/// The [`COMMON`] delay `key` goes to from `now`, or `None` for keys left to
/// others.
fn common_for_key(now: StreamDelay, key: &str) -> Option<StreamDelay> {
    let now = now.seconds();
    let last = COMMON[COMMON.len() - 1];
    let next = match key {
        "left" | "up" => COMMON.into_iter().rev().find(|one| *one < now).unwrap_or(0),
        "right" | "down" => COMMON
            .into_iter()
            .find(|one| *one > now)
            .unwrap_or(last.max(now)),
        "home" => 0,
        "end" => last,
        _ => return None,
    };
    StreamDelay::from_seconds(next).ok()
}
