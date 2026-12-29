//! The Instant Delay shortcuts of the Production tab (`TASK.md` 17.10d):
//! what each one sends, and their actions.

use gpui::{Action, App, Div, Entity, InteractiveElement, Window};
use openrecord_application::ports::instant_delay::DelayCommand;
use openrecord_domain::stream::delay::{DelayPreset, StreamDelay};

use super::super::actions::{
    ApplyDelayPreset, DelayDecrease, DelayEmergency, DelayIncrease, DelayOff, DelayOn,
    DelayPresetNext, DelayReturnToLive,
};
use super::QuickDelay;

/// What the shortcuts of 17.10d ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::views::production) enum DelayShortcut {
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

/// `action` runs `shortcut` on `delay`.
fn handler<A: Action>(
    delay: &Entity<QuickDelay>,
    shortcut: DelayShortcut,
) -> impl Fn(&A, &mut Window, &mut App) + 'static {
    let delay = delay.clone();
    move |_, window, cx| delay.update(cx, |control, cx| control.shortcut(shortcut, window, cx))
}

/// `root` with the handlers of the Instant Delay shortcuts.
pub(in crate::views::production) fn on_actions(root: Div, delay: &Entity<QuickDelay>) -> Div {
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
