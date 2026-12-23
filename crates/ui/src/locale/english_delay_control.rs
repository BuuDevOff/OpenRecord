//! The English table of the Instant Delay quick control of the transport
//! bar (ADR-0236, `TASK.md` 17.10a). Same rules as `english.rs`.

use super::Key;

/// The keys of the quick control with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // The state on the button, in words.
    (Key::DelayQuickOff, "Delay off"),
    (Key::DelayQuickReady, "Ready, {delay}"),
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
    // The menu.
    (Key::DelayQuickMenu, "Instant Delay presets and commands"),
    (Key::DelayQuickPresets, "Presets"),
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
