//! The English table of the Plugins page and the permission lines of
//! plugins (ADR-0233; the identifiers of `docs/architecture/plugins.md`
//! section 3).

use super::Key;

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
        Key::SearchWordsPlugins,
        "Extensions, add-ons, permissions, publisher",
    ),
];
