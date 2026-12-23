//! The English table of studio mode's transition settings, Mobile Program
//! view and preview switches (ADR-0291). The studio row's own words are in
//! `english_controls.rs`.

use super::Key;

/// The keys that are clauses joined into a sentence.
#[cfg(test)]
pub(super) const FRAGMENTS: &[Key] = &[
    Key::ServiceAStingerLastsBetween,
    Key::ServiceAStingerCutPointIsWithin,
];

/// The keys of the transition settings with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    // The transition settings.
    (Key::StudioSettingsOne, "Transition: {transition}"),
    (Key::StudioSettingsEach, "Transition: one per canvas"),
    (Key::StudioSettings, "Transition settings"),
    (Key::StudioSettingsFor, "Canvases these settings are for"),
    (Key::StudioSettingsLine, "{canvas}: {transition}"),
    (Key::StudioKind, "Kind of transition"),
    (Key::StudioKindCut, "Cut"),
    (Key::StudioKindFade, "Fade"),
    (Key::StudioKindWipe, "Wipe"),
    (Key::StudioKindStinger, "Stinger"),
    (Key::StudioTimed, "{kind}, {ms} ms"),
    (Key::StudioWiped, "{kind}, {ms} ms · {direction}"),
    (Key::StudioDirection, "Where the wipe goes"),
    (Key::StudioWipeLeft, "To the left"),
    (Key::StudioWipeRight, "To the right"),
    (Key::StudioWipeUp, "Upwards"),
    (Key::StudioWipeDown, "Downwards"),
    (Key::StudioDuration, "Duration in milliseconds"),
    (Key::StudioRange, "From {min} to {max}."),
    (Key::StudioNotInRange, "Enter a whole number from {min} to {max}."),
    // The stinger.
    (Key::StudioStingerChoose, "Choose folder…"),
    (Key::StudioStingerNone, "Choose the folder of the stinger: images with transparency, one per frame, played in the order of their names. Until then the transition stays as it was."),
    (Key::StudioStingerFolder, "Folder: {folder}"),
    (Key::StudioStingerReading, "Reading the images…"),
    (Key::StudioStingerRate, "Images per second"),
    (Key::StudioStingerCut, "Cut point in milliseconds"),
    (Key::StudioStingerCutHelp, "When the new scene replaces the old one, up to {max}."),
    (Key::StudioStingerRefused, "The stinger was not used: {reason}"),
    (Key::StudioStingerLength, "The images must last from {min} to {max} milliseconds at this rate. The transition stays as it was."),
    (Key::StudioStingerNotReady, "The stinger is drawn as a cut: {reason}"),
    // What the stingers say through the services.
    (Key::ServiceTheStingerFramesCannotBePlayed, "The stinger's frames cannot be played with this frame rate and cut point."),
    (Key::ServiceStingerFrameOfFailed, "Stinger frame {number} of {total}: {error}"),
    (Key::ServiceAStingerLastsBetween, "a stinger lasts between {min} and {max} milliseconds"),
    (Key::ServiceAStingerCutPointIsWithin, "a stinger's cut point is within its length"),
    // The previews.
    (Key::StudioMobileProgram, "Mobile · Program"),
    (Key::StudioProgramMobile, "Program, Mobile canvas"),
    (Key::StudioPreviewSwitch, "{canvas} canvas preview"),
    (Key::StudioPreviewOff, "Preview off"),
];
