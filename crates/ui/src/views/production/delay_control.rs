//! The Instant Delay quick control of the transport bar (`TASK.md`
//! 17.10a) and its shortcuts (17.10d; ADR-0236).
//!
//! One button beside Go Live says the delay in words, with an icon as
//! well as a colour: "Delay off", "Building, 45 s left", "Protected,
//! 90 s", "Degraded", "Not protected". A delay that is only asked for
//! never reads as protected, and one some channels stream without reads as
//! protected in part. Its accessible name is the whole sentence:
//! the state, the current and the target delay, and the protection. A
//! press opens a menu above it: what the delay is now and where it goes,
//! the built-in presets and the user's, Return to live and Emergency
//! protection.
//!
//! While a stream is delayed the menu also says how a lower delay is
//! reached (at once, or little by little; with what a skip jumps over
//! saved or not) and how the stream, or one of its delayed channels,
//! stops: play out what waits first, with the time left on the button, or
//! stop now and save it (ADR-0300). The transport bar's End stream stops
//! at once, a stream that plays out included.
//!
//! While a stream is delayed the menu also marks what is played now
//! (TASK.md 17.7a, 17.7c; ADR-0301): a menu, matchmaking, a loading screen
//! or an absence may be jumped over when the delay goes down little by
//! little, and what is marked Never replay does not come back in a replay.
//!
//! The shortcuts of the Production tab turn the last delay on, turn the
//! delay off, raise or lower it to the next built-in preset, apply the
//! next of the user's presets (the built-in ones when there are none),
//! ask for emergency protection and return to live. A command that
//! lowers the protection by a large drop is never confirmed for the
//! user: the controller refuses it, and the menu opens on the question,
//! Keep first.
//!
//! A command may wait for the disk the delay is kept on: commands go to the
//! background executor, one after the other, and the window goes on.
//!
//! Return to live and Emergency protection name, in the menu and to
//! screen readers, the keys their shortcuts are bound to now (ADR-0248),
//! and so does each of the user's presets that has a shortcut of its own
//! (TASK.md 17.10c, ADR-0302).
//!
//! The control is drawn only when the composition root gives the
//! interface an Instant Delay ([`UiServices::instant_delay`]); without
//! one the bar is as before and the shortcuts do nothing.

#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    anchored, deferred, div, point, prelude::*, Action, Anchor, App, ClickEvent, Context, Div,
    Entity, FocusHandle, KeyDownEvent, MouseDownEvent, Role, SharedString, Stateful, Subscription,
    Task, Toggled, Window,
};
use openrecord_application::ports::instant_delay::{
    DelayCommand, DelayCommandError, DelayMark, DelayReadout, DelayedStop, DestinationDelayReadout,
    InstantDelayControl, LoweringChoice, OpenMarks,
};
use openrecord_application::ports::preferences::DelayPreferences;
use openrecord_application::ports::streaming::{LinkStatus, StreamStatusPort};
use openrecord_application::services::delay_flashback::spans::MarkKind;
use openrecord_domain::ids::DestinationId;
use openrecord_domain::stream::delay::state::{OutputState, ProtectionState, StorageHealth};
use openrecord_domain::stream::delay::{DelayPreset, DelayUnit, StreamDelay};

use super::actions::{
    ApplyDelayPreset, DelayDecrease, DelayEmergency, DelayIncrease, DelayOff, DelayOn,
    DelayPresetNext, DelayReturnToLive, Shortcut, DELAY_EMERGENCY, DELAY_RETURN,
};
use super::hotkeys::{shown_preset, shown_shortcut};
use super::transport::reachable;
use crate::components::{
    button, icon, menu_caption, menu_item, menu_panel, menu_section, menu_separator, tooltip,
    ButtonKind, IconName, MenuItemLook, StatusTone,
};
use crate::locale::{self, fill, text, Key, Language};
use crate::services::UiServices;
use crate::theme::{Appearance, Palette};
use crate::tokens::{control, icon_size, px, radius, spacing};
use crate::views::settings::DelaySettingsSaved;

/// How often the readout is read while the control is shown.
const POLL: Duration = Duration::from_millis(250);

/// Gap between the button and the menu above it.
const MENU_OFFSET: f32 = 4.0;

/// Room kept between the menu and the window's edges.
const MENU_MARGIN: f32 = 8.0;

/// The menu's height at most: above the bar of a 540 px window, the
/// smallest, with room to spare.
const MENU_MAX_HEIGHT: f32 = 400.0;

/// What the shortcuts of 17.10d ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum DelayShortcut {
    /// Turn the last delay used on.
    On,
    /// Turn the delay off.
    Off,
    /// The next built-in preset above the target.
    Increase,
    /// The next built-in preset below the target.
    Decrease,
    /// The next of the user's presets, or of the built-in ones.
    Preset,
    /// Emergency protection.
    Emergency,
    /// Return to live.
    ReturnToLive,
}

/// What a shortcut sends, from the target in force, the last delay used
/// and the user's presets; `None` when there is nothing to send (no delay
/// was used yet).
pub(super) fn command_for(
    shortcut: DelayShortcut,
    target: StreamDelay,
    last: StreamDelay,
    presets: &[StreamDelay],
) -> Option<DelayCommand> {
    let built_in = DelayPreset::ALL.map(DelayPreset::delay);
    Some(match shortcut {
        DelayShortcut::On => {
            let on = if target.is_off() { last } else { target };
            if on.is_off() {
                return None;
            }
            DelayCommand::Target(on)
        }
        DelayShortcut::Off => DelayCommand::Target(StreamDelay::OFF),
        DelayShortcut::Increase => DelayCommand::Target(
            built_in
                .into_iter()
                .find(|delay| *delay > target)
                .unwrap_or(StreamDelay::MAX),
        ),
        DelayShortcut::Decrease => DelayCommand::Target(
            built_in
                .into_iter()
                .rev()
                .find(|delay| *delay < target)
                .unwrap_or(StreamDelay::OFF),
        ),
        DelayShortcut::Preset => {
            let cycle: Vec<StreamDelay> = if presets.is_empty() {
                built_in.into_iter().filter(|d| !d.is_off()).collect()
            } else {
                presets.to_vec()
            };
            let next = cycle
                .iter()
                .position(|delay| *delay == target)
                .map_or(0, |at| (at + 1) % cycle.len());
            DelayCommand::Target(*cycle.get(next)?)
        }
        DelayShortcut::Emergency => DelayCommand::EmergencyProtection,
        DelayShortcut::ReturnToLive => DelayCommand::ReturnToLive,
    })
}

/// `delay` in `unit`: `90 s` or `01:30`.
pub(super) fn delay_text(delay: StreamDelay, unit: DelayUnit, language: Language) -> String {
    match unit {
        DelayUnit::Seconds => fill(
            Key::DelaySecondsValue,
            language,
            &[("seconds", &delay.seconds_text())],
        ),
        DelayUnit::MinutesSeconds => delay.minutes_seconds_text(),
    }
}

/// Whole seconds of `duration`, down, at most the limit.
fn floor(duration: Duration) -> StreamDelay {
    let seconds = u32::try_from(duration.as_secs()).unwrap_or(u32::MAX);
    StreamDelay::from_seconds(seconds.min(StreamDelay::MAX_SECONDS)).unwrap_or(StreamDelay::MAX)
}

/// Whole seconds of `duration`, up, at most the limit.
fn ceil(duration: Duration) -> StreamDelay {
    let up = u64::from(duration.subsec_nanos() > 0);
    floor(Duration::from_secs(duration.as_secs().saturating_add(up)))
}

/// What the control shows for a readout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Shown {
    /// The state in words, on the button.
    pub(super) words: String,
    /// The icon beside them.
    pub(super) glyph: IconName,
    /// The colour of the icon; never the only sign.
    pub(super) tone: StatusTone,
    /// The whole sentence, the button's accessible name.
    pub(super) sentence: String,
    /// The current and the target delay, for the menu.
    pub(super) detail: String,
}

/// The words, icon and tone of `readout` while `live` channels stream
/// without a delay; `current` and `target` are the delays written in
/// `unit`.
fn look(
    readout: &DelayReadout,
    live: usize,
    unit: DelayUnit,
    language: Language,
    current: &str,
    target: &str,
) -> (String, IconName, StatusTone) {
    // A state that stops protecting has a glyph of its own, so it never
    // differs from a degraded one by colour alone.
    use IconName::{Close as Broken, Lock, LockOpen, Stop, Warning};
    use OutputState as O;
    use StatusTone::{Accent, Danger, Neutral, Warning as Watch};
    let state = readout.state;
    let said = |key, glyph, tone| (text(key, language).to_owned(), glyph, tone);
    let slot =
        |key, name, value: &str, glyph, tone| (fill(key, language, &[(name, value)]), glyph, tone);
    let active = state.protection == ProtectionState::Active;
    // The closed lock is for a stream none of whose channels is live.
    let lock = if active && live == 0 { Lock } else { LockOpen };
    if state.protection == ProtectionState::Violated {
        return said(Key::DelayQuickNotProtected, Broken, Danger);
    }
    if state.output != O::Failed {
        match state.storage {
            StorageHealth::Failed => return said(Key::DelayQuickStorageLost, Broken, Danger),
            StorageHealth::Degraded => return said(Key::DelayQuickDegraded, Warning, Watch),
            StorageHealth::Healthy => {}
        }
    }
    match state.output {
        O::Disabled => said(Key::DelayQuickOff, LockOpen, Neutral),
        O::Armed => slot(Key::DelayQuickReady, "delay", target, LockOpen, Neutral),
        O::Priming | O::IncreasingDelay => match readout.build_left {
            Some(left) => {
                let left = delay_text(ceil(left), unit, language);
                slot(Key::DelayQuickBuilding, "left", &left, LockOpen, Watch)
            }
            None => said(Key::DelayQuickBuildingUntimed, LockOpen, Watch),
        },
        O::Delayed if active && live > 0 => {
            slot(Key::DelayQuickPartly, "delay", current, lock, Watch)
        }
        O::Delayed if active && floor(readout.current) == readout.target => {
            slot(Key::DelayQuickProtected, "delay", current, Lock, Accent)
        }
        O::Delayed if active => (
            fill(
                Key::DelayQuickProtectedTo,
                language,
                &[("delay", current), ("target", target)],
            ),
            Lock,
            Accent,
        ),
        // Delayed content whose protection is not active yet is still
        // being built: never "Protected".
        O::Delayed => said(Key::DelayQuickBuildingUntimed, LockOpen, Watch),
        O::CatchingUp if readout.catch_up_left.is_some() => {
            let left = ceil(readout.catch_up_left.unwrap_or_default());
            let left = delay_text(left, unit, language);
            (
                fill(
                    Key::DelayQuickCatchingUp,
                    language,
                    &[("delay", target), ("left", &left)],
                ),
                lock,
                Watch,
            )
        }
        O::DecreasingDelay | O::CatchingUp => {
            slot(Key::DelayQuickLowering, "delay", target, lock, Watch)
        }
        O::ReturningToLive => said(Key::DelayQuickReturning, LockOpen, Watch),
        O::Reconnecting => said(Key::DelayQuickReconnecting, Warning, Watch),
        O::ProtectedFallback => said(Key::DelayQuickDegraded, Warning, Watch),
        O::Failed => said(Key::DelayQuickSuspended, Broken, Danger),
        O::Stopping => match readout.countdown {
            Some(left) => {
                let left = delay_text(ceil(left), unit, language);
                slot(Key::DelayQuickFinishing, "left", &left, Stop, Watch)
            }
            None => said(Key::DelayQuickStopping, Stop, Neutral),
        },
    }
}

/// What the control shows for `readout` while `live` channels stream
/// without a delay, delays in `unit`.
pub(super) fn shown(
    readout: &DelayReadout,
    live: usize,
    unit: DelayUnit,
    language: Language,
) -> Shown {
    let state = readout.state;
    let current = delay_text(floor(readout.current), unit, language);
    let target = delay_text(readout.target, unit, language);
    let (words, glyph, tone) = look(readout, live, unit, language, &current, &target);
    let protection = text(
        match state.protection {
            ProtectionState::Off => Key::DelayQuickProtectionOff,
            ProtectionState::Requested => Key::DelayQuickProtectionRequested,
            ProtectionState::Active if live > 0 => Key::DelayQuickProtectionPartly,
            ProtectionState::Active => Key::DelayQuickProtectionActive,
            ProtectionState::Violated => Key::DelayQuickProtectionViolated,
        },
        language,
    );
    let detail = fill(
        Key::DelayQuickDetail,
        language,
        &[("current", &current), ("target", &target)],
    );
    let sentence = fill(
        Key::DelayQuickSentence,
        language,
        &[
            ("name", text(Key::CategoryInstantDelay, language)),
            ("state", &words),
            ("detail", &detail),
            ("protection", protection),
        ],
    );
    Shown {
        words,
        glyph,
        tone,
        sentence,
        detail,
    }
}

/// How many of `destinations` stream live while the others are delayed. One
/// whose output ended is not counted; one whose status is not known is.
fn streaming_live(
    destinations: &[DestinationDelayReadout],
    stream: &dyn StreamStatusPort,
) -> usize {
    let live = |readout: &&DestinationDelayReadout| {
        readout.output == OutputState::Disabled && readout.target.is_off()
    };
    if !destinations.iter().any(|one| runs_delayed(one.output))
        || !destinations.iter().any(|one| live(&one))
    {
        return 0;
    }
    let statuses = stream.statuses();
    destinations
        .iter()
        .filter(live)
        .filter(|readout| {
            !statuses.iter().any(|link| {
                link.destination == readout.destination
                    && matches!(
                        link.status,
                        LinkStatus::Stopping | LinkStatus::Stopped | LinkStatus::Failed { .. }
                    )
            })
        })
        .count()
}

/// `shown` while emergency protection holds everything back: that comes
/// before the state it leaves the output in.
fn held_back(shown: Shown, language: Language) -> Shown {
    let words = text(Key::DelayQuickHeldBack, language).to_owned();
    Shown {
        sentence: shown.sentence.replacen(&shown.words, &words, 1),
        words,
        glyph: IconName::Stop,
        tone: StatusTone::Warning,
        ..shown
    }
}

/// What the menu says of the stream's destinations (ADR-0282): how many
/// stream live beside the delayed ones, how many public ones play below the
/// Competitive Protection minimum, and how many were suspended rather than
/// sent anything early. Nothing when none.
pub(super) fn destination_notes(
    destinations: &[DestinationDelayReadout],
    live: usize,
    language: Language,
) -> Vec<String> {
    let count = |keep: fn(&DestinationDelayReadout) -> bool| {
        destinations.iter().filter(|readout| keep(readout)).count()
    };
    let below = count(|readout| readout.below_minimum.is_some());
    let suspended = count(|readout| readout.output == OutputState::Failed);
    [
        (live, Key::DelayQuickLiveChannels),
        (below, Key::DelayQuickBelowMinimum),
        (suspended, Key::DelayQuickChannelsSuspended),
    ]
    .into_iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, key)| fill(key, language, &[("count", &count.to_string())]))
    .collect()
}

/// An entry of the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Entry {
    /// Reach this delay.
    Preset(StreamDelay),
    /// One of the user's presets, by its place in the list.
    UserPreset(usize),
    /// Reach lower delays little by little, or at once.
    Gradual,
    /// Save what a skip jumps over, or not.
    SaveSkipped,
    /// Mark what is captured from now on, or end the mark (ADR-0301).
    Mark(DelayMark),
    /// Play out what waits, then stop the stream.
    Finish,
    /// Stop the stream now and save what waits.
    SaveAndStop,
    /// As [`Self::Finish`], for one delayed channel, by its place in the
    /// destinations.
    FinishChannel(usize),
    /// As [`Self::SaveAndStop`], for one delayed channel.
    SaveChannel(usize),
    ReturnToLive,
    Emergency,
    /// Keep the delay, in the question.
    Keep,
    /// Lower it, in the question.
    Lower,
}

/// The shortcut that does what `entry` does, for the entries that have
/// one.
fn entry_shortcut(entry: Entry) -> Option<Shortcut> {
    match entry {
        Entry::ReturnToLive => Some(DELAY_RETURN),
        Entry::Emergency => Some(DELAY_EMERGENCY),
        Entry::Preset(_)
        | Entry::UserPreset(_)
        | Entry::Gradual
        | Entry::SaveSkipped
        | Entry::Mark(_)
        | Entry::Finish
        | Entry::SaveAndStop
        | Entry::FinishChannel(_)
        | Entry::SaveChannel(_)
        | Entry::Keep
        | Entry::Lower => None,
    }
}

/// The marks the menu offers, in order.
const MARKS: [DelayMark; 5] = [
    DelayMark::Skip(MarkKind::Menu),
    DelayMark::Skip(MarkKind::Matchmaking),
    DelayMark::Skip(MarkKind::Loading),
    DelayMark::Skip(MarkKind::Brb),
    DelayMark::NeverReplay,
];

/// What `mark` is called.
const fn mark_key(mark: DelayMark) -> Key {
    match mark {
        DelayMark::Skip(MarkKind::Menu) => Key::DelayMarkMenu,
        DelayMark::Skip(MarkKind::Matchmaking) => Key::DelayMarkMatchmaking,
        DelayMark::Skip(MarkKind::Loading) => Key::DelayMarkLoading,
        DelayMark::Skip(MarkKind::Brb) => Key::DelayMarkBrb,
        DelayMark::NeverReplay => Key::DelayMarkNeverReplay,
    }
}

/// Whether `mark` is open in `open`.
fn is_marked(open: OpenMarks, mark: DelayMark) -> bool {
    match mark {
        DelayMark::Skip(kind) => open.skip == Some(kind),
        DelayMark::NeverReplay => open.never_replay,
    }
}

/// Whether a stream plays delayed content, or is about to.
fn runs_delayed(output: OutputState) -> bool {
    !matches!(
        output,
        OutputState::Disabled | OutputState::Armed | OutputState::Failed
    )
}

/// A command on its way to the delay.
#[derive(Debug, Clone, Copy)]
struct Sent {
    command: DelayCommand,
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
    /// The names of the channels, for the ways one of them stops.
    names: Vec<(DestinationId, String)>,
    /// How a lower delay is reached.
    lowering: LoweringChoice,
    /// The marks open on what is captured now.
    marks: OpenMarks,
    /// The saved settings: the unit, the user's presets, the target.
    settings: DelayPreferences,
    /// The last delay other than off, for the shortcut that turns it on.
    last: StreamDelay,
    open: bool,
    highlighted: usize,
    /// A lowering the controller wants confirmed.
    question: Option<DelayCommand>,
    /// Why the last command was not taken.
    notice: Option<String>,
    button: FocusHandle,
    /// The focus to give at the next draw, once what holds it is drawn.
    pending_focus: Option<FocusHandle>,
    /// The pointer is over the button.
    button_hovered: bool,
    menu: FocusHandle,
    _poll: Option<Task<()>>,
    /// Reads the settings again after each save of the Instant Delay page.
    _saves: Option<Subscription>,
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
        let saves = service
            .is_some()
            .then(|| cx.observe_global::<DelaySettingsSaved>(Self::load_settings));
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
            names: Vec::new(),
            lowering: service
                .as_ref()
                .map_or_else(LoweringChoice::default, |service| service.lowering()),
            marks: service
                .as_ref()
                .map_or_else(OpenMarks::default, |service| service.open_marks()),
            service,
            settings: DelayPreferences::default(),
            last: StreamDelay::OFF,
            open: false,
            highlighted: 0,
            question: None,
            notice: None,
            button: cx.focus_handle().tab_stop(true),
            pending_focus: None,
            button_hovered: false,
            menu: cx.focus_handle(),
            _poll: poll,
            _saves: saves,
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
        let shown = shown(&self.readout, self.live, self.settings.unit, language);
        if self.holding {
            held_back(shown, language)
        } else {
            shown
        }
    }

    /// Whether the menu is open.
    #[cfg(test)]
    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    /// The lowering waiting for the user's answer.
    #[cfg(test)]
    pub(super) fn question(&self) -> Option<DelayCommand> {
        self.question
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

    /// Read the saved settings off the UI thread.
    pub(super) fn load_settings(&mut self, cx: &mut Context<'_, Self>) {
        if self.service.is_none() {
            return;
        }
        let Some((preferences, channels)) = cx.try_global::<UiServices>().map(|services| {
            (
                Arc::clone(&services.preferences),
                Arc::clone(&services.destination_service),
            )
        }) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let (read, names) = cx
                .background_executor()
                .spawn(async move {
                    let names = channels.list().unwrap_or_default();
                    let names = names
                        .into_iter()
                        .map(|channel| (channel.id, channel.channel))
                        .collect();
                    (preferences.delay_preferences(), names)
                })
                .await;
            let settings = read.ok().flatten().unwrap_or_default();
            let _ = this.update(cx, |control, cx| {
                control.remember(settings.target);
                control.names = names;
                control.settings = settings;
                if let Some(service) = &control.service {
                    control.lowering = service.lowering();
                }
                cx.notify();
            });
        })
        .detach();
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
            cx.notify();
        }
    }

    /// Run `shortcut`.
    pub(super) fn shortcut(
        &mut self,
        shortcut: DelayShortcut,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(command) = self.shortcut_command(shortcut, cx) {
            self.send(command, false, window, cx);
        }
    }

    /// Reach the delay of a preset whose own shortcut was pressed
    /// (TASK.md 17.10c): as choosing it in the menu does, a large drop
    /// asked first.
    fn apply_preset(&mut self, seconds: u32, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.service.is_none() {
            return;
        }
        if let Ok(delay) = StreamDelay::from_seconds(seconds) {
            self.send(DelayCommand::Target(delay), false, window, cx);
        }
    }

    /// Run `shortcut`, pressed while Open Record is in the background
    /// (ADR-0248): the command goes to the delay as from the window, from
    /// the delay read now (a window behind others may not have read it
    /// for a while). A command taken closes the menu without moving the
    /// focus of a window that is behind; a refusal or a large drop opens
    /// the menu on what to do, where the user finds it on coming back. A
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
                command,
                confirmed: false,
                background: true,
            },
            cx,
        );
    }

    /// The delay in force once every command on its way is done.
    fn heading(&self) -> StreamDelay {
        let last = self.waiting.back().or(self.doing.as_ref());
        match last.map(|sent| sent.command) {
            Some(DelayCommand::Target(delay)) => delay,
            Some(DelayCommand::ReturnToLive) => StreamDelay::OFF,
            Some(DelayCommand::EmergencyProtection) | None => self.readout.target,
        }
    }

    /// What `shortcut` sends now; `None` when no delay runs here, or when
    /// there is nothing to send, which opens the menu on why.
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
            self.open_menu(cx);
        }
        command
    }

    /// Send `command` and close the menu; a refusal opens it again on what
    /// to do.
    fn send(
        &mut self,
        command: DelayCommand,
        confirmed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.close_menu(window, cx);
        self.ask(
            Sent {
                command,
                confirmed,
                background: false,
            },
            cx,
        );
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
                let answer = cx
                    .background_executor()
                    .spawn(async move { service.command(sent.command, sent.confirmed) })
                    .await;
                let heard = this.update(cx, |control, cx| {
                    control.doing = control.waiting.pop_front();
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
    /// closes the menu without moving the focus, a refusal opens it on what
    /// to do.
    fn answered(
        &mut self,
        sent: Sent,
        answer: Result<(), DelayCommandError>,
        cx: &mut Context<'_, Self>,
    ) {
        let command = sent.command;
        let language = locale::language(cx);
        let refusal = match answer {
            Ok(()) => {
                if let DelayCommand::Target(delay) = command {
                    self.remember(delay);
                }
                self.question = None;
                self.notice = None;
                if sent.background && self.open {
                    self.open = false;
                    self.pending_focus = None;
                }
                self.refresh(cx);
                cx.notify();
                return;
            }
            Err(error) => error,
        };
        match refusal {
            DelayCommandError::NeedsConfirmation => {
                self.question = Some(command);
                self.notice = None;
            }
            DelayCommandError::Unavailable => {
                self.notice = Some(text(Key::DelayQuickUnavailable, language).to_owned());
            }
            DelayCommandError::Refused(reason) => {
                self.notice = Some(fill(
                    Key::DelayQuickRefused,
                    language,
                    &[("reason", &reason)],
                ));
            }
        }
        self.open_menu(cx);
    }

    fn open_menu(&mut self, cx: &mut Context<'_, Self>) {
        self.open = true;
        self.highlighted = 0;
        // The menu is drawn at the next frame: it takes the keys then.
        self.pending_focus = Some(self.menu.clone());
        cx.notify();
    }

    fn close_menu(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.open {
            return;
        }
        self.open = false;
        self.question = None;
        if self.menu.contains_focused(window, cx) || self.pending_focus.take().is_some() {
            self.button.focus(window, cx);
        }
        cx.notify();
    }

    fn toggle_menu(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.open {
            self.close_menu(window, cx);
        } else {
            self.notice = None;
            self.load_settings(cx);
            self.open_menu(cx);
        }
    }

    /// The entries of the menu, in order.
    fn entries(&self) -> Vec<Entry> {
        if self.question.is_some() {
            return vec![Entry::Keep, Entry::Lower];
        }
        DelayPreset::ALL
            .into_iter()
            .map(|preset| Entry::Preset(preset.delay()))
            .chain((0..self.settings.presets.len()).map(Entry::UserPreset))
            .chain(self.running_entries())
            .chain([Entry::ReturnToLive, Entry::Emergency])
            .collect()
    }

    /// The entries only a delayed stream has: how its delay goes down and
    /// how it stops, for all its channels, and for each one when several
    /// are delayed.
    fn running_entries(&self) -> Vec<Entry> {
        if !runs_delayed(self.readout.state.output) {
            return Vec::new();
        }
        let mut entries: Vec<Entry> = MARKS.into_iter().map(Entry::Mark).collect();
        entries.extend([Entry::Gradual, Entry::SaveSkipped]);
        if self.readout.countdown.is_none() {
            entries.push(Entry::Finish);
        }
        entries.push(Entry::SaveAndStop);
        let delayed: Vec<usize> = self
            .destinations
            .iter()
            .enumerate()
            .filter(|(_, readout)| runs_delayed(readout.output))
            .map(|(at, _)| at)
            .collect();
        if delayed.len() > 1 {
            for at in delayed {
                if self.destinations[at].output != OutputState::Stopping {
                    entries.push(Entry::FinishChannel(at));
                }
                entries.push(Entry::SaveChannel(at));
            }
        }
        entries
    }

    /// Reach lower delays as `choice` says from now on.
    fn set_lowering(&mut self, choice: LoweringChoice, cx: &mut Context<'_, Self>) {
        if let Some(service) = &self.service {
            service.set_lowering(choice);
            self.lowering = service.lowering();
            cx.notify();
        }
    }

    /// Begin `mark` on what is captured from now on, or end it: the menu
    /// stays open, its state beside it.
    fn toggle_mark(&mut self, mark: DelayMark, cx: &mut Context<'_, Self>) {
        let Some(service) = &self.service else {
            return;
        };
        match service.mark(mark) {
            Ok(open) => {
                self.marks = open;
                self.notice = None;
            }
            Err(DelayCommandError::Refused(reason)) => {
                self.notice = Some(fill(
                    Key::DelayQuickRefused,
                    locale::language(cx),
                    &[("reason", &reason)],
                ));
            }
            Err(DelayCommandError::NeedsConfirmation | DelayCommandError::Unavailable) => {
                let language = locale::language(cx);
                self.notice = Some(text(Key::DelayQuickUnavailable, language).to_owned());
            }
        }
        cx.notify();
    }

    /// Stop the stream, or the channel at `channel` of its destinations, as
    /// `stop` says, on the background executor: a stop waits for the
    /// channels to close.
    fn stop_stream(
        &mut self,
        stop: DelayedStop,
        channel: Option<usize>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let channel = match channel {
            None => None,
            Some(at) => match self.destinations.get(at) {
                Some(readout) => Some(readout.destination),
                None => return,
            },
        };
        self.close_menu(window, cx);
        let live = Arc::clone(&cx.global::<UiServices>().live);
        let language = locale::language(cx);
        cx.spawn(async move |this, cx| {
            let stopped = cx
                .background_executor()
                .spawn(async move { live.stop_delayed(stop, channel) })
                .await;
            let _ = this.update(cx, |control, cx| {
                if let Err(error) = stopped {
                    control.notice = Some(fill(
                        Key::DelayQuickRefused,
                        language,
                        &[("reason", &error.to_string())],
                    ));
                    control.open_menu(cx);
                }
                control.refresh(cx);
            });
        })
        .detach();
    }

    /// The name of the channel at `at` of the stream's destinations.
    fn channel_name(&self, at: usize) -> &str {
        self.destinations
            .get(at)
            .and_then(|readout| {
                self.names
                    .iter()
                    .find(|(id, _)| *id == readout.destination)
                    .map(|(_, name)| name.as_str())
            })
            .unwrap_or_default()
    }

    fn choose(&mut self, entry: Entry, window: &mut Window, cx: &mut Context<'_, Self>) {
        match entry {
            Entry::Preset(delay) => self.send(DelayCommand::Target(delay), false, window, cx),
            Entry::UserPreset(index) => {
                if let Some(preset) = self.settings.presets.get(index) {
                    self.send(DelayCommand::Target(preset.delay), false, window, cx);
                }
            }
            Entry::Gradual => self.set_lowering(
                LoweringChoice {
                    gradual: !self.lowering.gradual,
                    ..self.lowering
                },
                cx,
            ),
            Entry::SaveSkipped => self.set_lowering(
                LoweringChoice {
                    save_skipped: !self.lowering.save_skipped,
                    ..self.lowering
                },
                cx,
            ),
            Entry::Mark(mark) => self.toggle_mark(mark, cx),
            Entry::Finish => self.stop_stream(DelayedStop::Finish, None, window, cx),
            Entry::SaveAndStop => self.stop_stream(DelayedStop::SaveRemaining, None, window, cx),
            Entry::FinishChannel(at) => {
                self.stop_stream(DelayedStop::Finish, Some(at), window, cx);
            }
            Entry::SaveChannel(at) => {
                self.stop_stream(DelayedStop::SaveRemaining, Some(at), window, cx);
            }
            Entry::ReturnToLive => self.send(DelayCommand::ReturnToLive, false, window, cx),
            Entry::Emergency => self.send(DelayCommand::EmergencyProtection, false, window, cx),
            Entry::Keep => self.close_menu(window, cx),
            Entry::Lower => {
                if let Some(command) = self.question.take() {
                    self.send(command, true, window, cx);
                }
            }
        }
    }

    /// A key on the open menu; `true` when it was used.
    fn menu_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<'_, Self>) -> bool {
        let entries = self.entries();
        let last = entries.len().saturating_sub(1);
        match key {
            "down" => self.highlighted = (self.highlighted + 1).min(last),
            "up" => self.highlighted = self.highlighted.saturating_sub(1),
            "home" => self.highlighted = 0,
            "end" => self.highlighted = last,
            "enter" | "space" => {
                if let Some(entry) = entries.get(self.highlighted).copied() {
                    self.choose(entry, window, cx);
                }
                return true;
            }
            "escape" | "tab" => {
                self.close_menu(window, cx);
                return true;
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    fn entry_label(&self, entry: Entry, language: Language) -> String {
        let unit = self.settings.unit;
        match entry {
            Entry::Preset(delay) if delay.is_off() => {
                text(Key::DelayQuickPresetOff, language).to_owned()
            }
            Entry::Preset(delay) => delay_text(delay, unit, language),
            Entry::UserPreset(index) => {
                self.settings
                    .presets
                    .get(index)
                    .map_or_else(String::new, |preset| {
                        format!(
                            "{} · {}",
                            preset.name,
                            delay_text(preset.delay, unit, language)
                        )
                    })
            }
            Entry::Gradual => text(Key::DelayQuickGradual, language).to_owned(),
            Entry::SaveSkipped => text(Key::DelayQuickSaveSkipped, language).to_owned(),
            Entry::Mark(mark) => text(mark_key(mark), language).to_owned(),
            Entry::Finish => text(Key::DelayQuickFinish, language).to_owned(),
            Entry::SaveAndStop => text(Key::DelayQuickSaveAndStop, language).to_owned(),
            Entry::FinishChannel(at) => fill(
                Key::DelayQuickFinishChannel,
                language,
                &[("name", self.channel_name(at))],
            ),
            Entry::SaveChannel(at) => fill(
                Key::DelayQuickSaveChannel,
                language,
                &[("name", self.channel_name(at))],
            ),
            Entry::ReturnToLive => text(Key::DelayQuickReturnToLive, language).to_owned(),
            Entry::Emergency => text(Key::DelayQuickEmergency, language).to_owned(),
            Entry::Keep => text(Key::DelayQuickKeep, language).to_owned(),
            Entry::Lower => text(Key::DelayQuickLower, language).to_owned(),
        }
    }

    /// `panel` with the menu's entries, under their headings.
    fn with_entries(
        &self,
        mut panel: Stateful<Div>,
        palette: &Palette,
        language: Language,
        cx: &mut Context<'_, Self>,
    ) -> Stateful<Div> {
        let target = self.readout.target;
        let entries = self.entries();
        let mut section = None;
        for (index, entry) in entries.into_iter().enumerate() {
            let heading = match entry {
                Entry::Preset(_) => Some(Key::DelayQuickPresets),
                Entry::UserPreset(_) => Some(Key::DelayPresetsSection),
                Entry::Mark(_) => Some(Key::DelayMarksSection),
                Entry::Gradual | Entry::SaveSkipped => Some(Key::DelayQuickLowerSection),
                Entry::Finish
                | Entry::SaveAndStop
                | Entry::FinishChannel(_)
                | Entry::SaveChannel(_) => Some(Key::DelayQuickStopSection),
                _ => None,
            };
            if heading != section {
                if heading.is_none() || section.is_some() {
                    panel = panel.child(menu_separator(palette));
                }
                if let Some(heading) = heading {
                    panel = panel.child(menu_section(text(heading, language), palette));
                }
                section = heading;
            }
            // The keys bound now, not the defaults.
            let keys = match entry {
                Entry::UserPreset(at) => shown_preset(cx, at),
                _ => entry_shortcut(entry).map(|shortcut| shown_shortcut(cx, shortcut)),
            };
            let switched = match entry {
                Entry::Gradual => Some(self.lowering.gradual),
                Entry::SaveSkipped => Some(self.lowering.save_skipped),
                Entry::Mark(mark) => Some(is_marked(self.marks, mark)),
                _ => None,
            };
            // Its state in words, never by a mark alone.
            let state = switched.map(|on| {
                let key = if on { Key::WidgetOn } else { Key::WidgetOff };
                SharedString::from(text(key, language))
            });
            let look = MenuItemLook {
                label: self.entry_label(entry, language).into(),
                shortcut: keys.as_ref().map(|keys| keys.label.clone()).or(state),
                disabled: None,
                highlighted: self.highlighted == index,
            };
            let mut item = menu_item(("delay-entry", index), &look, palette)
                .on_hover(cx.listener(move |control, hovering: &bool, _, cx| {
                    if *hovering {
                        control.highlighted = index;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |control, _: &ClickEvent, window, cx| {
                    control.choose(entry, window, cx);
                }));
            let chosen = match entry {
                Entry::Preset(delay) => Some(delay == target),
                Entry::UserPreset(at) => {
                    Some(self.settings.presets.get(at).map(|p| p.delay) == Some(target))
                }
                _ => None,
            };
            if let Some(keys) = keys {
                item = item.aria_keyshortcuts(keys.aria);
            }
            if let Some(on) = switched {
                item = item.role(Role::MenuItemCheckBox).aria_toggled(if on {
                    Toggled::True
                } else {
                    Toggled::False
                });
            }
            if let Some(chosen) = chosen {
                item = item.role(Role::MenuItemRadio).aria_toggled(if chosen {
                    Toggled::True
                } else {
                    Toggled::False
                });
            }
            #[cfg(test)]
            let item = item.debug_selector(move || format!("delay-entry-{index}"));
            panel = panel.child(item);
        }
        panel
    }

    fn render_menu(
        &self,
        palette: &Palette,
        language: Language,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let shown = self.shown(language);
        let mut panel = menu_panel("delay-menu", text(Key::DelayQuickMenu, language), palette)
            // Every preset does not fit a short window: the menu scrolls.
            .max_h(px(MENU_MAX_HEIGHT))
            .overflow_y_scroll()
            .track_focus(&self.menu)
            .on_key_down(cx.listener(|control, event: &KeyDownEvent, window, cx| {
                let modifiers = event.keystroke.modifiers;
                if modifiers.control || modifiers.alt || modifiers.platform {
                    return;
                }
                if control.menu_key(event.keystroke.key.as_str(), window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down_out(cx.listener(
                |control, _: &MouseDownEvent, window: &mut Window, cx| {
                    // A press on the button is left to its click, which
                    // closes the menu.
                    if !control.button_hovered {
                        control.close_menu(window, cx);
                    }
                },
            ))
            .child(menu_section(shown.words.clone(), palette))
            .child(menu_caption(shown.detail.clone(), palette));
        for (index, said) in destination_notes(&self.destinations, self.live, language)
            .into_iter()
            .enumerate()
        {
            panel = panel.child(
                menu_caption(said, palette)
                    .id(("delay-destinations", index))
                    .role(Role::Alert),
            );
        }
        if let Some(command) = self.question {
            let to = match command {
                DelayCommand::Target(delay) => delay,
                DelayCommand::ReturnToLive | DelayCommand::EmergencyProtection => StreamDelay::OFF,
            };
            panel = panel.child(menu_caption(
                fill(
                    Key::DelayQuickQuestion,
                    language,
                    &[("delay", &delay_text(to, self.settings.unit, language))],
                ),
                palette,
            ));
        }
        if let Some(notice) = &self.notice {
            panel = panel.child(
                menu_caption(notice.clone(), palette)
                    .id("delay-notice")
                    .role(Role::Alert),
            );
        }
        let panel = self.with_entries(panel, palette, language, cx);
        #[cfg(test)]
        let panel = panel.debug_selector(|| "delay-menu".to_owned());
        div().absolute().top_0().left_0().child(
            deferred(
                anchored()
                    .anchor(Anchor::BottomLeft)
                    .offset(point(px(0.0), px(-MENU_OFFSET)))
                    .snap_to_window_with_margin(px(MENU_MARGIN))
                    .child(panel),
            )
            .with_priority(2),
        )
    }
}

impl Render for QuickDelay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        if let Some(focus) = self.pending_focus.take() {
            window.defer(cx, move |window, cx| window.focus(&focus, cx));
        }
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
        .aria_expanded(self.open)
        .on_click(cx.listener(|control, _: &ClickEvent, window, cx| {
            control.toggle_menu(window, cx);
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
        let menu = self.open.then(|| self.render_menu(&palette, language, cx));
        // The button's own hover is its tooltip's: the area around it
        // tells the menu a press there is the button's.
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
            .children(menu)
    }
}

/// `action` runs `shortcut` on `delay`.
fn handler<A: Action>(
    delay: &Entity<QuickDelay>,
    shortcut: DelayShortcut,
) -> impl Fn(&A, &mut Window, &mut App) + 'static {
    let delay = delay.clone();
    move |_, window, cx| delay.update(cx, |control, cx| control.shortcut(shortcut, window, cx))
}

/// `root` with the handlers of the Instant Delay shortcuts.
pub(super) fn on_actions(root: Div, delay: &Entity<QuickDelay>) -> Div {
    let preset = delay.clone();
    let root = root.on_action(move |action: &ApplyDelayPreset, window, cx| {
        preset.update(cx, |control, cx| {
            control.apply_preset(action.seconds, window, cx);
        });
    });
    root.on_action(handler::<DelayOn>(delay, DelayShortcut::On))
        .on_action(handler::<DelayOff>(delay, DelayShortcut::Off))
        .on_action(handler::<DelayIncrease>(delay, DelayShortcut::Increase))
        .on_action(handler::<DelayDecrease>(delay, DelayShortcut::Decrease))
        .on_action(handler::<DelayPresetNext>(delay, DelayShortcut::Preset))
        .on_action(handler::<DelayEmergency>(delay, DelayShortcut::Emergency))
        .on_action(handler::<DelayReturnToLive>(
            delay,
            DelayShortcut::ReturnToLive,
        ))
}
