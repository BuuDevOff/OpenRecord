//! The English table of the source inspector (ADR-0207).

use super::Key;

/// The keys of the source inspector with their English text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::InspectorColorCorrection, "Color correction"),
    (Key::InspectorChroma, "Chroma key"),
    (Key::InspectorImageMask, "Image mask"),
    (Key::InspectorAddColorCorrection, "Add color correction"),
    (Key::InspectorAddChroma, "Add chroma key"),
    (Key::InspectorAddImageMask, "Add image mask"),
    (Key::InspectorBlendNormal, "Normal"),
    (Key::InspectorBlendAdd, "Add"),
    (Key::InspectorBlendMultiply, "Multiply"),
    (Key::InspectorBlendScreen, "Screen"),
    (Key::InspectorBrightness, "Brightness"),
    (Key::InspectorContrast, "Contrast"),
    (Key::InspectorSaturation, "Saturation"),
    (Key::InspectorGamma, "Gamma"),
    (Key::InspectorHueShift, "Hue shift"),
    (Key::InspectorOpacity, "Opacity"),
    (Key::InspectorSimilarity, "Similarity"),
    (Key::InspectorSmoothness, "Smoothness"),
    (Key::InspectorSpill, "Spill reduction"),
    (Key::InspectorKeyRed, "Key red"),
    (Key::InspectorKeyGreen, "Key green"),
    (Key::InspectorKeyBlue, "Key blue"),
    (Key::InspectorSource, "Source"),
    (Key::InspectorScene, "Scene"),
    (Key::InspectorKnobName, "{filter} {knob}"),
    (Key::InspectorFilterName, "{filter} {place} of {count}"),
    (
        Key::InspectorFilterNameOff,
        "{filter} {place} of {count}, off",
    ),
    // Filters made by plugins (ADR-0451).
    (Key::InspectPluginFilters, "Filters made by plugins"),
    (Key::InspectPluginAdd, "Add {name}"),
    (
        Key::InspectPluginRunning,
        "Made by a plugin. It applies before Open Record's own filters.",
    ),
    (
        Key::InspectPluginStarting,
        "The plugin is starting. The source is shown without this filter until then.",
    ),
    (
        Key::InspectPluginOff,
        "The plugin is off, so the source is shown without this filter. Turn it on in Settings > Plugins.",
    ),
    (
        Key::InspectPluginStopped,
        "The plugin stopped unexpectedly, so the source is shown without this filter. Settings > Plugins says whether it starts again.",
    ),
    (
        Key::InspectPluginMissing,
        "The plugin is not installed, so the source is shown without this filter.",
    ),
    (
        Key::InspectPluginLate,
        "The plugin takes too long, so the source is shown without this filter until it answers.",
    ),
    (
        Key::InspectPluginUnreadable,
        "The picture of this source stays on the graphics card, where plugins cannot filter it, so it is shown without this filter.",
    ),
    (
        Key::InspectPluginLateCount,
        "Times a source was shown without it since Open Record started, because the plugin took too long: {count}.",
    ),
];
