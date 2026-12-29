//! The words of the Instant Delay control: the state on its button and in
//! its accessible name, delays, and the notes on the stream's channels.

use std::time::Duration;

use openrecord_application::ports::instant_delay::{DelayReadout, DestinationDelayReadout};
use openrecord_application::ports::streaming::{LinkStatus, StreamStatusPort};
use openrecord_domain::stream::delay::state::{OutputState, ProtectionState, StorageHealth};
use openrecord_domain::stream::delay::{DelayUnit, StreamDelay};

use crate::components::{IconName, StatusTone};
use crate::locale::{fill, text, Key, Language};

/// `delay` as the user reads delays: `1 min 30 s`, or `01:30` when they
/// chose minutes and seconds.
pub(super) fn delay_text(delay: StreamDelay, unit: DelayUnit, language: Language) -> String {
    match unit {
        DelayUnit::Seconds => {
            let (minutes, seconds) = (delay.seconds() / 60, delay.seconds() % 60);
            let key = match (minutes, seconds) {
                (0, _) => Key::DelaySecondsValue,
                (_, 0) => Key::DelayQuickMinutes,
                _ => Key::DelayQuickMinutesSeconds,
            };
            let (minutes, seconds) = (minutes.to_string(), seconds.to_string());
            fill(
                key,
                language,
                &[("minutes", &minutes), ("seconds", &seconds)],
            )
        }
        DelayUnit::MinutesSeconds => delay.minutes_seconds_text(),
    }
}

/// Whole seconds of `duration`, down, at most the limit.
pub(super) fn floor(duration: Duration) -> StreamDelay {
    let seconds = u32::try_from(duration.as_secs()).unwrap_or(u32::MAX);
    StreamDelay::from_seconds(seconds.min(StreamDelay::MAX_SECONDS)).unwrap_or(StreamDelay::MAX)
}

/// Whole seconds of `duration`, up, at most the limit.
pub(super) fn ceil(duration: Duration) -> StreamDelay {
    let up = u64::from(duration.subsec_nanos() > 0);
    floor(Duration::from_secs(duration.as_secs().saturating_add(up)))
}

/// What the control shows for a readout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::views::production) struct Shown {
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
/// without a delay, each channel with its own delay when `separate`;
/// `current` and `target` are the delays written in `unit`.
fn look(
    readout: &DelayReadout,
    live: usize,
    separate: bool,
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
        O::Armed if separate => said(Key::DelayQuickEach, LockOpen, Neutral),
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
        // One number would not tell what each of them plays.
        O::Delayed if active && separate => said(Key::DelayQuickEach, Lock, Accent),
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
/// without a delay, each channel with its own delay when `separate`, delays
/// in `unit`.
pub(super) fn shown(
    readout: &DelayReadout,
    live: usize,
    separate: bool,
    unit: DelayUnit,
    language: Language,
) -> Shown {
    let state = readout.state;
    let current = delay_text(floor(readout.current), unit, language);
    let target = delay_text(readout.target, unit, language);
    let (words, glyph, tone) = look(readout, live, separate, unit, language, &current, &target);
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
pub(super) fn streaming_live(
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
pub(super) fn held_back(shown: Shown, language: Language) -> Shown {
    let words = text(Key::DelayQuickHeldBack, language).to_owned();
    Shown {
        sentence: shown.sentence.replacen(&shown.words, &words, 1),
        words,
        glyph: IconName::Stop,
        tone: StatusTone::Warning,
        ..shown
    }
}

/// What the panel says of the stream's destinations (ADR-0282): how many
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

/// Whether a stream plays delayed content, or is about to.
pub(super) fn runs_delayed(output: OutputState) -> bool {
    !matches!(
        output,
        OutputState::Disabled | OutputState::Armed | OutputState::Failed
    )
}
