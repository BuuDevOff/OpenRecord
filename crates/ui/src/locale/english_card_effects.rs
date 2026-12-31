//! The English table of the effects of plugins (ADR-0467).

use super::Key;

/// The keys of the effects with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::EffectReady, "Runs on the graphics card."),
    (Key::EffectPreparing, "The effect is being prepared. The source is shown without it until then."),
    (Key::EffectFailed, "The effect does not run, so the source is shown without it: {error}"),
    (Key::EffectNoFile, "No shader file is chosen, so the source is shown without this effect."),
    (Key::EffectFileUnreadable, "The shader file is not there, is not text or is over 64 KB, so the source is shown without this effect."),
    (Key::EffectTooSlow, "The effect took the graphics card too long, so it was turned off on this source. Change its settings, or try again."),
    (Key::EffectNotHere, "Effects of plugins are not available on this system. The source is shown without this one."),
    (Key::EffectTryAgain, "Try again"),
    (Key::EffectPreset, "Preset"),
    (Key::EffectOwnValues, "Your own"),
    (Key::EffectReset, "Reset settings"),
];
