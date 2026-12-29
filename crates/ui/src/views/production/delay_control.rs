//! The Instant Delay control of the transport bar (`TASK.md` 17.10a,
//! 17.12b) and its shortcuts (17.10d; ADR-0236, ADR-0420).
//!
//! One button beside Go Live says the delay in words, with an icon as
//! well as a colour: "Delay off", "Delay, 1 min", "Delay per channel",
//! "Building, 45 s left", "Protected, 1 min 30 s", "Degraded", "Not
//! protected". A delay that is only asked for never reads as protected,
//! and one some channels stream without reads as protected in part. Its
//! accessible name is the whole sentence: the state, the current and the
//! target delay, and the protection (`words.rs`).
//!
//! A press opens a panel above it (`panel.rs`, drawn by `draw.rs`): the
//! delay in large, a field in seconds, a slider that gives most of its room
//! to the short delays, five common delays, whether they are for all the
//! channels or for one of them (`channels.rs`), Return to live and
//! Emergency protection. What it is for is a stream channel, never a source. Its last part, More
//! (`more.rs`), has the user's presets and, while a stream is delayed, the
//! marks, the way down and the ways to stop.
//!
//! The shortcuts of the Production tab (`shortcuts.rs`) turn the last delay
//! on, turn the delay off, raise or lower it to the next built-in preset,
//! apply the next of the user's presets (the built-in ones when there are
//! none), ask for emergency protection and return to live. They are for all
//! the channels. A command that lowers the protection by a large drop is
//! never confirmed for the user: it is refused, and the panel opens on the
//! question, Keep first.
//!
//! A command may wait for the disk the delay is kept on: commands go to the
//! background executor, one after the other, and the window goes on.
//!
//! The control is drawn only when the composition root gives the
//! interface an Instant Delay ([`UiServices::instant_delay`]); without
//! one the bar is as before and the shortcuts do nothing.

mod channels;
mod draw;
mod more;
mod panel;
mod shortcuts;
#[cfg(test)]
mod tests;
mod words;

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    div, prelude::*, ClickEvent, Context, EventEmitter, FocusHandle, Role, SharedString,
    Subscription, Task, Window,
};
use openrecord_application::ports::instant_delay::{
    ChannelDelays, DelayCommand, DelayCommandError, DelayReadout, DestinationDelayReadout,
    InstantDelayControl, LoweringChoice, OpenMarks,
};
use openrecord_application::ports::preferences::DelayPreferences;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::platform::PlatformInfo;
use openrecord_domain::stream::delay::StreamDelay;

use self::panel::Panel;
use self::shortcuts::command_for;
pub(super) use self::shortcuts::{on_actions, DelayShortcut};
use self::words::{held_back, shown, streaming_live, Shown};
use super::transport::reachable;
use crate::components::{button, icon, tooltip, ButtonKind};
use crate::locale::{self, fill, text, Key, Language, Locale};
use crate::services::UiServices;
use crate::theme::Appearance;
use crate::tokens::{control, icon_size, px, radius, spacing};
use crate::views::settings::DelaySettingsSaved;

/// How often the readout is read while the control is shown.
const POLL: Duration = Duration::from_millis(250);

/// The delays of the channels are read again once in this many polls, while
/// the panel is open: they come from the disk.
const CHANNELS_EVERY: u32 = 8;

/// What is asked of the delay: of every channel, or of one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ask {
    /// All the channels: it ends their separate delays.
    All(DelayCommand),
    /// This channel alone.
    Channel(DestinationId, StreamDelay),
}

/// A lowering the controller wants confirmed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Question {
    ask: Ask,
    /// The delay it would play.
    to: StreamDelay,
}

/// A channel as the panel names it.
#[derive(Debug, Clone)]
struct Channel {
    id: DestinationId,
    name: String,
    platform: Option<&'static PlatformInfo>,
}

/// The user asked for the page where channels are added.
pub(super) struct AddChannel;

impl EventEmitter<AddChannel> for QuickDelay {}

/// A command on its way to the delay.
#[derive(Debug, Clone, Copy)]
struct Sent {
    ask: Ask,
    confirmed: bool,
    /// Asked while the window is behind others.
    background: bool,
}

/// The quick control: see the module documentation.
pub(super) struct QuickDelay {
    service: Option<Arc<dyn InstantDelayControl>>,
    /// The command the delay is doing.
    doing: Option<Sent>,
    /// The commands to send after it, in the order they were asked.
    waiting: VecDeque<Sent>,
    readout: DelayReadout,
    /// Emergency protection holds everything back.
    holding: bool,
    /// What each destination of the running stream plays.
    destinations: Vec<DestinationDelayReadout>,
    /// How many of them stream live beside delayed ones.
    live: usize,
    /// The user's channels; `None` until they are read.
    channels: Option<Vec<Channel>>,
    /// The delay of each channel, as last read.
    delays: ChannelDelays,
    /// Bumped when `delays` is set, so that an older read never replaces
    /// what a command answered.
    delays_read: u64,
    /// How a lower delay is reached.
    lowering: LoweringChoice,
    /// The marks open on what is captured now.
    marks: OpenMarks,
    /// The saved settings: the unit, the user's presets, the target.
    settings: DelayPreferences,
    /// The last delay other than off, for the shortcut that turns it on.
    last: StreamDelay,
    panel: Panel,
    /// A lowering the controller wants confirmed.
    question: Option<Question>,
    /// Why the last command was not taken.
    notice: Option<String>,
    button: FocusHandle,
    /// The focus to give at the next draw, once what holds it is drawn.
    pending_focus: Option<FocusHandle>,
    /// The pointer is over the button.
    button_hovered: bool,
    _poll: Option<Task<()>>,
    /// The saves of the Instant Delay page, the language and the field.
    _subscriptions: Vec<Subscription>,
}

impl QuickDelay {
    /// The control over the Instant Delay of the services, if any.
    pub(super) fn new(cx: &mut Context<'_, Self>) -> Self {
        let service = cx
            .try_global::<UiServices>()
            .and_then(|services| services.instant_delay.clone());
        let poll = service.is_some().then(|| {
            cx.spawn(async move |this, cx| loop {
                cx.background_executor().timer(POLL).await;
                if this.update(cx, QuickDelay::refresh).is_err() {
                    break;
                }
            })
        });
        let mut subscriptions = vec![cx.observe_global::<Locale>(Self::relabel)];
        if service.is_some() {
            subscriptions.push(cx.observe_global::<DelaySettingsSaved>(Self::load_settings));
        }
        let (panel, typed) = Panel::new(cx);
        subscriptions.push(typed);
        let mut control = Self {
            readout: service
                .as_ref()
                .map_or(DelayReadout::OFF, |service| service.readout()),
            holding: service.as_ref().is_some_and(|service| service.holds_back()),
            destinations: service
                .as_ref()
                .map_or_else(Vec::new, |service| service.destinations()),
            live: 0,
            doing: None,
            waiting: VecDeque::new(),
            channels: None,
            delays: ChannelDelays::default(),
            delays_read: 0,
            lowering: service
                .as_ref()
                .map_or_else(LoweringChoice::default, |service| service.lowering()),
            marks: service
                .as_ref()
                .map_or_else(OpenMarks::default, |service| service.open_marks()),
            service,
            settings: DelayPreferences::default(),
            last: StreamDelay::OFF,
            panel,
            question: None,
            notice: None,
            button: cx.focus_handle().tab_stop(true),
            pending_focus: None,
            button_hovered: false,
            _poll: poll,
            _subscriptions: subscriptions,
        };
        control.remember(control.readout.target);
        control.load_settings(cx);
        control
    }

    /// Whether the bar draws the control.
    pub(super) fn is_available(&self) -> bool {
        self.service.is_some()
    }

    /// What the control shows now.
    pub(super) fn shown(&self, language: Language) -> Shown {
        let shown = shown(
            &self.readout,
            self.live,
            self.separate(),
            self.settings.unit,
            language,
        );
        if self.holding {
            held_back(shown, language)
        } else {
            shown
        }
    }

    /// Whether the panel is open.
    #[cfg(test)]
    pub(super) fn is_open(&self) -> bool {
        self.panel.is_open()
    }

    /// The lowering of every channel waiting for the user's answer.
    #[cfg(test)]
    pub(super) fn question(&self) -> Option<DelayCommand> {
        match self.question?.ask {
            Ask::All(command) => Some(command),
            Ask::Channel(..) => None,
        }
    }

    /// Why the last command was not taken.
    #[cfg(test)]
    pub(super) fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    fn remember(&mut self, delay: StreamDelay) {
        if !delay.is_off() {
            self.last = delay;
        }
    }

    /// Read the saved settings, the channels and their delays off the UI
    /// thread.
    pub(super) fn load_settings(&mut self, cx: &mut Context<'_, Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        let Some((preferences, channels)) = cx.try_global::<UiServices>().map(|services| {
            (
                Arc::clone(&services.preferences),
                Arc::clone(&services.destination_service),
            )
        }) else {
            return;
        };
        let read_from = self.delays_read;
        cx.spawn(async move |this, cx| {
            let (read, listed, delays) = cx
                .background_executor()
                .spawn(async move {
                    (
                        preferences.delay_preferences(),
                        channels.list(),
                        service.channels(),
                    )
                })
                .await;
            let settings = read.ok().flatten().unwrap_or_default();
            let _ = this.update(cx, |control, cx| {
                let was_for = control.one_id();
                control.remember(settings.target);
                control.settings = settings;
                if let Ok(listed) = listed {
                    let unnamed = text(Key::ChannelUnnamed, locale::language(cx));
                    control.channels = Some(
                        listed
                            .into_iter()
                            .map(|channel| Channel::of(&channel, unnamed))
                            .collect(),
                    );
                }
                if control.delays_read == read_from {
                    control.set_delays(delays);
                }
                control.forget_draft_of(was_for, cx);
                if let Some(service) = &control.service {
                    control.lowering = service.lowering();
                }
                control.sync(cx);
            });
        })
        .detach();
    }

    /// Each channel has its own delay; never through a relay, which gives
    /// them all the same one whatever was saved for each.
    pub(super) const fn separate(&self) -> bool {
        self.delays.separate && !self.delays.relayed
    }

    fn set_delays(&mut self, delays: ChannelDelays) {
        self.delays = delays;
        self.delays_read = self.delays_read.wrapping_add(1);
    }

    /// Read the readout again; redraw when it changed.
    fn refresh(&mut self, cx: &mut Context<'_, Self>) {
        let Some(service) = &self.service else {
            return;
        };
        let readout = service.readout();
        let destinations = service.destinations();
        let live = cx.try_global::<UiServices>().map_or(0, |services| {
            streaming_live(&destinations, services.stream_status.as_ref())
        });
        let marks = service.open_marks();
        let holding = service.holds_back();
        if readout != self.readout
            || destinations != self.destinations
            || live != self.live
            || marks != self.marks
            || holding != self.holding
        {
            self.marks = marks;
            self.holding = holding;
            self.remember(readout.target);
            self.readout = readout;
            self.destinations = destinations;
            self.live = live;
            self.sync(cx);
        }
        // The delays of the channels are read from the disk: now and then,
        // and only for a panel that shows them.
        if self.panel.is_open() {
            self.panel.polls = self.panel.polls.wrapping_add(1);
            if self.panel.polls.is_multiple_of(CHANNELS_EVERY) {
                self.load_settings(cx);
            }
        }
    }

    /// Run `shortcut`: for all the channels.
    pub(super) fn shortcut(&mut self, shortcut: DelayShortcut, cx: &mut Context<'_, Self>) {
        if let Some(command) = self.shortcut_command(shortcut, cx) {
            self.send(Ask::All(command), false, cx);
        }
    }

    /// Reach the delay of a preset whose own shortcut was pressed
    /// (TASK.md 17.10c), for all the channels, a large drop asked first.
    fn apply_preset(&mut self, seconds: u32, cx: &mut Context<'_, Self>) {
        if self.service.is_none() {
            return;
        }
        if let Ok(delay) = StreamDelay::from_seconds(seconds) {
            self.send(Ask::All(DelayCommand::Target(delay)), false, cx);
        }
    }

    /// Run `shortcut`, pressed while Open Record is in the background
    /// (ADR-0248): the command goes to the delay as from the window, from
    /// the delay read now (a window behind others may not have read it
    /// for a while). A command taken closes the panel without moving the
    /// focus of a window that is behind; a refusal or a large drop opens
    /// the panel on what to do, where the user finds it on coming back. A
    /// large drop is never confirmed for the user.
    pub(super) fn background_shortcut(
        &mut self,
        shortcut: DelayShortcut,
        cx: &mut Context<'_, Self>,
    ) {
        self.refresh(cx);
        let Some(command) = self.shortcut_command(shortcut, cx) else {
            return;
        };
        self.ask(
            Sent {
                ask: Ask::All(command),
                confirmed: false,
                background: true,
            },
            cx,
        );
    }

    /// The delay of all the channels once every command on its way is done.
    fn heading(&self) -> StreamDelay {
        let last = self
            .waiting
            .iter()
            .rev()
            .chain(self.doing.as_ref())
            .find_map(|sent| match sent.ask {
                Ask::All(DelayCommand::Target(delay)) => Some(delay),
                Ask::All(DelayCommand::ReturnToLive) => Some(StreamDelay::OFF),
                Ask::All(DelayCommand::EmergencyProtection) | Ask::Channel(..) => None,
            });
        last.unwrap_or(self.readout.target)
    }

    /// What `shortcut` sends now; `None` when no delay runs here, or when
    /// there is nothing to send, which opens the panel on why.
    fn shortcut_command(
        &mut self,
        shortcut: DelayShortcut,
        cx: &mut Context<'_, Self>,
    ) -> Option<DelayCommand> {
        self.service.as_ref()?;
        let presets: Vec<StreamDelay> = self
            .settings
            .presets
            .iter()
            .map(|preset| preset.delay)
            .collect();
        let command = command_for(shortcut, self.heading(), self.last, &presets);
        if command.is_none() {
            self.notice = Some(text(Key::DelayQuickNoDelay, locale::language(cx)).to_owned());
            self.open_on_answer(cx);
        }
        command
    }

    /// Send `ask`; a refusal, or a question, is shown in the panel.
    fn send(&mut self, ask: Ask, confirmed: bool, cx: &mut Context<'_, Self>) {
        self.question = None;
        self.notice = None;
        let background = false;
        self.ask(
            Sent {
                ask,
                confirmed,
                background,
            },
            cx,
        );
        cx.notify();
    }

    /// Send `sent` once the commands before it are done, on the background
    /// executor: a longer delay may wait for its disk.
    fn ask(&mut self, sent: Sent, cx: &mut Context<'_, Self>) {
        let Some(service) = self.service.clone() else {
            return;
        };
        self.waiting.push_back(sent);
        if self.doing.is_some() {
            return;
        }
        self.doing = self.waiting.pop_front();
        cx.spawn(async move |this, cx| {
            while let Ok(Some(sent)) = this.read_with(cx, |control, _| control.doing) {
                let service = Arc::clone(&service);
                let (answer, delays) = cx
                    .background_executor()
                    .spawn(async move {
                        let answer = asked(service.as_ref(), sent);
                        (answer, service.channels())
                    })
                    .await;
                let heard = this.update(cx, |control, cx| {
                    control.doing = control.waiting.pop_front();
                    let was_for = control.one_id();
                    control.set_delays(delays);
                    control.forget_draft_of(was_for, cx);
                    control.answered(sent, answer, cx);
                });
                if heard.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Show what the delay answered to `sent`: one taken in the background
    /// closes the panel without moving the focus, a refusal or a question
    /// opens it.
    fn answered(&mut self, sent: Sent, answer: Answer, cx: &mut Context<'_, Self>) {
        let language = locale::language(cx);
        if self.doing.is_none() {
            self.panel.answered();
        }
        match answer {
            Answer::Taken => {
                if let Ask::All(DelayCommand::Target(delay)) | Ask::Channel(_, delay) = sent.ask {
                    self.remember(delay);
                }
                // One about another channel still waits for its answer.
                self.question = self.question.filter(|question| {
                    matches!((question.ask, sent.ask),
                        (Ask::Channel(asked, _), Ask::Channel(taken, _)) if asked != taken)
                });
                self.notice = None;
                if sent.background && self.panel.is_open() {
                    self.panel.shut();
                    self.pending_focus = None;
                } else if self.panel.is_raised() && self.question.is_none() {
                    // What it opened on is over; it had taken the focus.
                    self.panel.shut();
                    self.pending_focus = Some(self.button.clone());
                }
                self.refresh(cx);
                self.sync(cx);
                return;
            }
            Answer::Asks(to) => {
                self.question = Some(Question { ask: sent.ask, to });
                self.notice = None;
            }
            Answer::Refused(DelayCommandError::Refused(reason)) => {
                self.notice = Some(fill(
                    Key::DelayQuickRefused,
                    language,
                    &[("reason", &reason)],
                ));
            }
            Answer::Refused(
                DelayCommandError::Unavailable | DelayCommandError::NeedsConfirmation,
            ) => {
                self.notice = Some(text(Key::DelayQuickUnavailable, language).to_owned());
            }
        }
        self.sync(cx);
        self.open_on_answer(cx);
    }
}

/// What the delay answered.
enum Answer {
    Taken,
    /// It lowers the protection a lot, to this delay: confirm it first.
    Asks(StreamDelay),
    Refused(DelayCommandError),
}

/// Ask `service` what `sent` asks. May wait for a disk.
fn asked(service: &dyn InstantDelayControl, sent: Sent) -> Answer {
    let (answer, to) = match sent.ask {
        Ask::All(command) => (
            service.command(command, sent.confirmed),
            match command {
                DelayCommand::Target(delay) => delay,
                DelayCommand::ReturnToLive | DelayCommand::EmergencyProtection => StreamDelay::OFF,
            },
        ),
        Ask::Channel(channel, delay) => {
            (service.set_channel(channel, delay, sent.confirmed), delay)
        }
    };
    match (answer, sent.ask) {
        (Ok(()), _) => Answer::Taken,
        (Err(DelayCommandError::NeedsConfirmation), Ask::Channel(channel, delay)) => {
            Answer::Asks(service.would_play(channel, delay))
        }
        (Err(DelayCommandError::NeedsConfirmation), Ask::All(_)) => Answer::Asks(to),
        (Err(error), _) => Answer::Refused(error),
    }
}

impl Render for QuickDelay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        if let Some(focus) = self.pending_focus.take() {
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
        self.wire_panel(window, cx);
        let palette = cx.global::<Appearance>().settings.palette();
        let language = locale::language(cx);
        let shown = self.shown(language);
        let kind = ButtonKind::Secondary;
        // Its name is the whole sentence; the words may give way to an
        // ellipsis in a narrow bar, never the icon.
        let words = div().min_w(px(0.0)).truncate().child(shown.words.clone());
        let element = button(
            "delay-control",
            SharedString::default(),
            kind,
            false,
            &palette,
        )
        .flex_shrink(1.0)
        .min_w(px(control::LG))
        .px(px(spacing::S))
        .gap(px(spacing::XS + 2.0))
        .child(icon(shown.glyph, icon_size::MD, shown.tone.color(&palette)))
        .child(words)
        .role(Role::Button)
        .aria_label(shown.sentence.clone())
        .aria_expanded(self.panel.is_open())
        .on_click(cx.listener(|control, _: &ClickEvent, window, cx| {
            control.toggle_panel(window, cx);
        }));
        #[cfg(test)]
        let element = element.debug_selector(|| "delay-control".to_owned());
        // The whole sentence, on hover and on keyboard focus: the words may
        // be cut short in a narrow bar.
        let element = tooltip(
            element,
            "delay-tip",
            shown.sentence.clone(),
            &self.button,
            &palette,
            window,
            cx,
        );
        let element = reachable(element, &self.button, radius::MD, &palette, window);
        let panel = self
            .panel
            .is_open()
            .then(|| self.render_panel(&palette, language, window, cx));
        // The button's own hover is its tooltip's: the area around it
        // tells the panel a press there is the button's.
        div()
            .id("delay-control-area")
            .relative()
            .flex()
            .flex_shrink(1.0)
            .min_w(px(control::LG))
            .on_hover(cx.listener(|control, hovering: &bool, _, _| {
                control.button_hovered = *hovering;
            }))
            .child(element)
            .children(panel)
    }
}
