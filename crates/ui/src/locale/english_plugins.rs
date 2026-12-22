//! The English table of the Plugins page and the permission lines of
//! plugins (ADR-0233; the identifiers of `docs/architecture/plugins.md`
//! section 3).

use super::Key;

/// The reasons a plugin was refused: clauses said after a colon, so they
/// start small.
#[cfg(test)]
pub(super) const FRAGMENTS: &[Key] = &[
    Key::PluginsWhyUntrusted,
    Key::PluginsWhyDamaged,
    Key::PluginsWhyInvalid,
    Key::PluginsWhyIncompatible,
    Key::PluginsWhyWrongSystem,
    Key::PluginsWhyNotGranted,
    Key::PluginsWhyNotInstalled,
    Key::PluginsWhyStorage,
    Key::PluginsWhyUnsigned,
    Key::PluginsWhyRevoked,
    Key::PluginsWhyNewerFormat,
];

/// The keys of the Plugins page with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CategoryPlugins, "Plugins"),
    (
        Key::CategoryPluginsSummary,
        "Installed plugins, what they may do and whether they run.",
    ),
    (
        Key::PluginsUnavailable,
        "Plugins are not available in this build.",
    ),
    (Key::PluginsInstalled, "Installed plugins"),
    (Key::PluginsReading, "Reading the installed plugins…"),
    (Key::PluginsNone, "No plugin is installed."),
    (
        Key::PluginsNotRead,
        "The installed plugins could not be read from the plugins folder.",
    ),
    (Key::PluginsBy, "By {publisher}, version {version}"),
    (
        Key::PluginsRunsAsProgram,
        "Runs as a program on this computer, with your rights.",
    ),
    (
        Key::PluginsRunsSandboxed,
        "Runs in a sandbox inside Open Record.",
    ),
    (
        Key::PluginsRollback,
        "Version {version} is kept to go back to.",
    ),
    (Key::PluginsPermissions, "Permissions"),
    (Key::PluginsNoPermissions, "No permission."),
    (Key::PluginsStateOff, "Off"),
    (
        Key::PluginsStateNotStarted,
        "On, starts at the next normal launch",
    ),
    (Key::PluginsStateStarting, "Starting"),
    (Key::PluginsStateRunning, "Running"),
    (
        Key::PluginsStateFaulted,
        "Stopped, starts again soon ({faults} stops in 10 minutes)",
    ),
    (
        Key::PluginsStateQuarantined,
        "Turned off after stopping 4 times in 10 minutes",
    ),
    (
        Key::PluginsLaterInstall,
        "Installing, updating and removing plugins from this page.",
    ),
    (
        Key::PluginsLaterMedia,
        "Plugins that send pictures and sound to Open Record.",
    ),
    (Key::PluginsSizeBytes, "{count} bytes"),
    (Key::PluginsSizeKib, "{count} KiB"),
    (Key::PluginsSizeMib, "{count} MiB"),
    (Key::PluginsSizeGib, "{count} GiB"),
    (
        Key::PluginsConsentReadScenes,
        "See your scenes and which one is live",
    ),
    (Key::PluginsConsentSwitchScenes, "Switch the live scene"),
    (
        Key::PluginsConsentReadOutputState,
        "See whether you are recording or streaming, and their statistics",
    ),
    (
        Key::PluginsConsentControlOutputs,
        "Start and stop your recordings and streams",
    ),
    (
        Key::PluginsConsentReadChat,
        "Read the messages of your chat",
    ),
    (
        Key::PluginsConsentSendChat,
        "Send chat messages in your name",
    ),
    (Key::PluginsConsentNotify, "Show notifications"),
    (
        Key::PluginsConsentStorage,
        "Keep up to {size} of its own data",
    ),
    (Key::PluginsConsentVideoSource, "Provide a video source"),
    (Key::PluginsConsentAudioSource, "Provide an audio source"),
    (
        Key::PluginsConsentAudioEffect,
        "Process the sound of an audio track",
    ),
    (
        Key::PluginsConsentVideoFilter,
        "Process the video of a source",
    ),
    (
        Key::PluginsConsentStreamOutput,
        "Receive your live stream, picture and sound, and send it elsewhere",
    ),
    (
        Key::PluginsConsentRunsAsProgram,
        "This plugin runs as a program on this computer with your rights. It can read and change your files and use the network. Install it only if you trust its publisher.",
    ),
    (Key::PluginsConsentCheckBox, "I understand and want to allow this"),
    (Key::PluginsTurnOn, "Turn on…"),
    (Key::PluginsTurnOff, "Turn off"),
    (Key::PluginsTurningOn, "Turning on…"),
    (Key::PluginsTurningOff, "Turning off…"),
    (Key::PluginsConsentTitle, "Allow {name} to run?"),
    (Key::PluginsConsentIntro, "{name}, by {publisher}, will be able to:"),
    (Key::PluginsConsentNothing, "It asks for no permission."),
    (Key::PluginsConsentAllow, "Allow and turn on"),
    (Key::PluginsConsentCancel, "Cancel"),
    (Key::PluginsNotTurnedOn, "{name} could not be turned on: {reason}"),
    (Key::PluginsNotTurnedOff, "{name} could not be turned off: {reason}"),
    (Key::PluginsWhyUntrusted, "its package is not signed by a key you trust."),
    (Key::PluginsWhyDamaged, "its files were changed since it was installed."),
    (Key::PluginsWhyInvalid, "it is not a valid Open Record plugin."),
    (Key::PluginsWhyIncompatible, "it needs a different version of Open Record."),
    (Key::PluginsWhyWrongSystem, "it does not run on this system."),
    (Key::PluginsWhyNotGranted, "it needs permissions that were not granted."),
    (Key::PluginsWhyNotInstalled, "it is no longer installed."),
    (Key::PluginsWhyStorage, "the plugins folder could not be read or written."),
    (Key::PluginsNoticeStopped, "{name} stopped unexpectedly"),
    (Key::PluginsNoticeStoppedBody, "Open Record starts it again in a moment."),
    (Key::PluginsNoticeTurnedOff, "{name} was turned off"),
    (
        Key::PluginsNoticeTurnedOffBody,
        "It stopped 4 times in 10 minutes. Turn it on again in Settings > Plugins.",
    ),
    (Key::PluginsNoticeNotStarted, "{name} could not be started"),
    (Key::PluginsNoticeNotStartedBody, "It was turned off: {reason}"),
    (Key::PluginsWhyUnsigned, "it is not signed, so nobody vouches for its files."),
    (Key::PluginsWhyRevoked, "the registry withdrew this version."),
    (Key::PluginsWhyNewerFormat, "its package is in a newer format, which needs a newer version of Open Record."),
    (
        Key::SearchWordsPlugins,
        "Extensions, add-ons, permissions, publisher",
    ),
];
