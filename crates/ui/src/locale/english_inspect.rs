//! The English table of the source inspector's panel (ADR-0294).

use super::Key;

/// The keys of the source inspector's panel with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::InspectCloseName, "Close the inspector"),
    (Key::InspectClose, "Close"),
    (
        Key::InspectInstances,
        "This source is used in {count} places. What you set here is for this one only.",
    ),
    (Key::InspectItemOpacity, "Opacity of the item"),
    (Key::InspectBlend, "Blend mode"),
    (Key::InspectBlendName, "Blend mode {mode}"),
    (Key::InspectFilterOn, "{filter} {number} on"),
    (Key::InspectUp, "Up"),
    (Key::InspectDown, "Down"),
    (Key::InspectRemove, "Remove"),
    (Key::InspectUpName, "Move {filter} {number} up"),
    (Key::InspectDownName, "Move {filter} {number} down"),
    (Key::InspectRemoveName, "Remove {filter} {number}"),
    (Key::InspectKeyColor, "Key color"),
    (Key::InspectKeyColorName, "Key color {name}"),
    (Key::InspectChooseName, "Choose the mask image"),
    (Key::InspectChoose, "Choose…"),
    (Key::InspectNoImage, "No image: nothing is masked."),
    (Key::InspectClearName, "Clear the mask image"),
    (Key::InspectClear, "Clear"),
    (Key::InspectMaskChannel, "Mask channel"),
    (Key::InspectChannel, "Channel"),
    (Key::InspectAlpha, "Alpha"),
    (Key::InspectLuma, "Luma"),
    (Key::InspectMaskChannelName, "Mask channel {name}"),
    (Key::InspectInvertName, "Invert the mask"),
    (Key::InspectInvert, "Invert"),
    (Key::InspectTitle, "Effects of {name}"),
    (Key::InspectFilters, "Filters, in the order they apply"),
    (Key::InspectNoFilter, "No filter yet."),
    (
        Key::InspectNoSource,
        "Only an item showing a source takes an opacity, a blend mode or filters.",
    ),
    (
        Key::InspectNotApplied,
        "The change was not applied: {error}.",
    ),
    (Key::InspectMagenta, "Magenta"),
    (Key::InspectReconnectName, "Reconnect the source"),
];
