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
];
