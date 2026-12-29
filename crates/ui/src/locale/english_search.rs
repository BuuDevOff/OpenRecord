//! The English table of the Settings search (ADR-0208): the field, its
//! results, and the keywords that find what a label does not say. A
//! keyword list is a comma-separated list of words a person might type,
//! not a sentence.

use super::Key;

/// The keys of the Settings search with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SearchField, "Search settings"),
    (Key::SearchResults, "Search results"),
    (
        Key::SearchNone,
        "Nothing in Settings matches “{query}”. Try another word.",
    ),
    (
        Key::SearchKeys,
        "Up and Down pick a result, Enter opens it and Escape clears the search.",
    ),
    // Keywords.
    (Key::SearchWordsTheme, "Dark, light, colours, colors"),
    (Key::SearchWordsGlass, "Transparency, translucent, frosted"),
    (Key::SearchWordsDisplay, "Screen, size, zoom, animation"),
    (
        Key::SearchWordsOpacity,
        "Transparency, see-through, translucent",
    ),
    (Key::SearchWordsBlur, "Frost, frosted, background, behind"),
    (Key::SearchWordsMaterial, "Acrylic, Mica, wallpaper"),
    (
        Key::SearchWordsLight,
        "Ambient, colour, color, reflections, edges",
    ),
    (Key::SearchWordsGlow, "Halo, shine, active controls"),
    (Key::SearchWordsOpaque, "Solid, no glass, transparency"),
    (Key::SearchWordsOpaqueCanvases, "Preview, solid, background"),
    (Key::SearchWordsPointer, "Mouse, cursor, sheen"),
    (Key::SearchWordsScale, "Size, zoom, bigger, smaller, text"),
    (Key::SearchWordsMotion, "Animation, reduce motion, movement"),
    (
        Key::SearchWordsPreviewQuality,
        "Resolution, performance, pixels",
    ),
    (
        Key::SearchWordsLayout,
        "Arrange, panels, focus, mixer, presets",
    ),
    (Key::SearchWordsSelection, "Tracks, canvases, recorded"),
    (
        Key::SearchWordsClips,
        "Replay, last moments, game, length, sound, startup",
    ),
    (
        Key::SearchWordsEncoder,
        "Codec, bitrate, quality, H.264, HEVC, AV1, graphics card",
    ),
    (
        Key::SearchWordsDevices,
        "Microphone, input, buffer, latency",
    ),
    (
        Key::SearchWordsSources,
        "Microphone, application, game, add, delay, sync",
    ),
    (
        Key::SearchWordsSystem,
        "Computer, GPU, capabilities, drivers",
    ),
    (
        Key::SearchWordsOther,
        "OBS Studio, Streamlabs, Medal, import, profile, scene collection, clips",
    ),
    (
        Key::SearchWordsNotifications,
        "Toasts, alerts, system, Windows, background",
    ),
    (
        Key::SearchWordsBackground,
        "Global, shortcuts, hotkeys, game, behind",
    ),
];
