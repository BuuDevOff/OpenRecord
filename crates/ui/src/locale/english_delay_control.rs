//! The English table of the Instant Delay control of the transport bar and
//! its panel (ADR-0236, ADR-0420; `TASK.md` 17.10a, 17.12b). Same
//! rules as `english.rs`.

use super::Key;

/// What stands beside a value or a name, and starts small.
#[cfg(test)]
pub(super) const FRAGMENTS: &[Key] = &[
    Key::DelayPanelSeconds,
    Key::DelayPanelNoDelay,
    Key::DelayPanelChannelOff,
];

/// The keys of the quick control with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // The state on the button, in words.
    (Key::DelayQuickOff, "Delay off"),
    (Key::DelayQuickReady, "Delay, {delay}"),
    (Key::DelayQuickBuilding, "Building, {left} left"),
    (Key::DelayQuickBuildingUntimed, "Building"),
    (Key::DelayQuickProtected, "Protected, {delay}"),
    (Key::DelayQuickProtectedTo, "Protected, {delay} → {target}"),
    (Key::DelayQuickPartly, "Partly protected, {delay}"),
    (Key::DelayQuickLowering, "Lowering to {delay}"),
    (Key::DelayQuickReturning, "Returning to live"),
    (Key::DelayQuickReconnecting, "Reconnecting"),
    (Key::DelayQuickStopping, "Stopping"),
    (
        Key::DelayQuickCatchingUp,
        "Lowering to {delay}, about {left} left",
    ),
    (Key::DelayQuickFinishing, "Finishing, {left} left"),
    (Key::DelayQuickDegraded, "Degraded"),
    (Key::DelayQuickSuspended, "Suspended: no fallback left"),
    (Key::DelayQuickStorageLost, "Degraded: no storage"),
    (Key::DelayQuickNotProtected, "Not protected"),
    // The protection, in the accessible name.
    (Key::DelayQuickProtectionOff, "Protection off"),
    (
        Key::DelayQuickProtectionRequested,
        "Protection not active yet",
    ),
    (Key::DelayQuickProtectionActive, "Protection active"),
    (
        Key::DelayQuickProtectionPartly,
        "Protection active on the delayed channels only",
    ),
    (
        Key::DelayQuickProtectionViolated,
        "Protection broken: the leak guard held back a packet",
    ),
    (
        Key::DelayQuickDetail,
        "Current delay {current}, target {target}",
    ),
    (
        Key::DelayQuickSentence,
        "{name}: {state}. {detail}. {protection}.",
    ),
    // The panel.
    (Key::DelayQuickEach, "Delay per channel"),
    (Key::DelayQuickMinutes, "{minutes} min"),
    (Key::DelayQuickMinutesSeconds, "{minutes} min {seconds} s"),
    (Key::DelayPanelClose, "Close Instant Delay"),
    (Key::DelayPanelField, "Delay in seconds"),
    (Key::DelayPanelSeconds, "seconds"),
    (Key::DelayPanelSlider, "Delay"),
    (Key::DelayPanelCommon, "Common delays"),
    (Key::DelayPanelApplyTo, "Apply to"),
    (Key::DelayPanelAll, "All channels"),
    (Key::DelayPanelOne, "One channel at a time"),
    (Key::DelayPanelNoDelay, "no delay"),
    (Key::DelayPanelChannelOff, "off"),
    (
        Key::DelayPanelRelay,
        "All channels: the relay gives them the same delay.",
    ),
    (
        Key::DelayPanelNoChannel,
        "No channel yet. The delay will apply to the ones you add.",
    ),
    (Key::DelayPanelAllDelay, "All channels go out {delay} late."),
    (
        Key::DelayPanelAllLive,
        "All channels go out without a delay.",
    ),
    (
        Key::DelayPanelEach,
        "Each channel has its own delay. A delay chosen here is for all of them.",
    ),
    (Key::DelayPanelOneDelay, "{name} goes out {delay} late."),
    (Key::DelayPanelOneLive, "{name} goes out without a delay."),
    (Key::DelayPanelPlays, "{name} is {delay} behind."),
    (
        Key::DelayPanelGoing,
        "{name} is {current} behind, going to {delay}.",
    ),
    (Key::DelayPanelLiveNow, "{name} is live without a delay."),
    (
        Key::DelayPanelSuspended,
        "{name} is suspended until the stream ends.",
    ),
    (
        Key::DelayPanelNotInStream,
        "{name} is not in this stream: its delay cannot change now.",
    ),
    (
        Key::DelayPanelRaised,
        "Competitive Protection keeps at least {delay}.",
    ),
    (
        Key::DelayPanelBelow,
        "This is below the Competitive Protection minimum of {delay}.",
    ),
    (Key::DelayPanelEnter, "Press Enter to apply {delay}."),
    (Key::DelayPanelRelease, "Release to apply."),
    (Key::DelayPanelSending, "Applying the delay…"),
    (
        Key::DelayPanelQuestion,
        "Lower the delay of {name} to {delay}? This is a large drop in protection.",
    ),
    (Key::DelayPanelMore, "More"),
    (Key::DelayQuickPresetOff, "Off"),
    (Key::DelayQuickLowerSection, "When the delay goes down"),
    (Key::DelayQuickGradual, "Little by little"),
    (Key::DelayQuickSaveSkipped, "Save what is skipped"),
    (Key::DelayQuickStopSection, "Stop the stream"),
    (Key::DelayQuickFinish, "Play what waits, then stop"),
    (Key::DelayQuickSaveAndStop, "Stop now and save what waits"),
    (
        Key::DelayQuickFinishChannel,
        "{name}: play what waits, then stop",
    ),
    (
        Key::DelayQuickSaveChannel,
        "{name}: stop now and save what waits",
    ),
    (Key::DelayQuickReturnToLive, "Return to live"),
    (Key::DelayQuickEmergency, "Emergency protection"),
    (
        Key::DelayQuickQuestion,
        "Lower the delay to {delay}? This is a large drop in protection.",
    ),
    (Key::DelayQuickKeep, "Keep the delay"),
    (Key::DelayQuickLower, "Lower it"),
    (
        Key::DelayQuickUnavailable,
        "Instant Delay does not run in this build.",
    ),
    (Key::DelayQuickRefused, "Not applied: {reason}"),
    (
        Key::DelayQuickNoDelay,
        "Choose a delay first: none was used yet.",
    ),
    (Key::DelayQuickHeldBack, "Emergency: held back"),
    (
        Key::DelayQuickLiveChannels,
        "Channels that stream live, without a delay: {count}.",
    ),
    (
        Key::DelayQuickBelowMinimum,
        "Public channels below the Competitive Protection minimum: {count}.",
    ),
    (
        Key::DelayQuickChannelsSuspended,
        "Channels suspended rather than sent anything early: {count}. End Live, then go live \
         again to bring them back.",
    ),
];
