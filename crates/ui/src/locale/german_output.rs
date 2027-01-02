//! The German texts of `english_output.rs`.

use super::Key;

/// The keys of the encoder section with their German text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::OutputCodecLabel, "Codec der Aufnahmen"),
    (Key::OutputCodecAutomatic, "Automatisch"),
    (
        Key::OutputCodecAutomaticHelp,
        "Empfohlen: AV1, von dieser Grafikkarte encodiert. Laufen ein Stream oder die \
         Clips, nutzt die Aufnahme stattdessen deren Encoder mit, in H.264.",
    ),
    (Key::OutputCodecUsual, "Wie der Stream"),
    (
        Key::OutputCodecAv1Help,
        "Auf der Grafikkarte encodiert, getrennt vom Stream, ohne B-Frames.",
    ),
    (
        Key::OutputCodecNoAv1,
        "Diese Grafikkarte encodiert kein AV1: Wählen Sie einen anderen Codec. Eine \
         GeForce RTX 40 oder neuer kann es.",
    ),
    (
        Key::OutputCodecVp9Help,
        "Auf dem Prozessor encodiert, getrennt vom Stream: höchstens 1280×720 mit 30 \
         Bildern pro Sekunde.",
    ),
    (
        Key::OutputCodecNoVp9,
        "VP9 wird nicht angeboten: Dieser Computer hat keinen Encoder dafür. Er kommt mit \
         den „VP9 Video Extensions“ aus dem Microsoft Store; starten Sie Open Record nach \
         der Installation neu.",
    ),
    (
        Key::RemuxNotVp9,
        "Aufnahmen in VP9 werden nicht umgewandelt: Open Record schreibt VP9 nicht in ein \
         klassisches MP4.",
    ),
    (Key::OutputEncoderSection, "Video-Encoder"),
    (
        Key::OutputEncoderUnknown,
        "Diese Version sagt nicht, welcher Encoder aufnimmt, daher lässt er sich hier \
         nicht einstellen.",
    ),
    (
        Key::OutputEncoderReading,
        "Encoder-Einstellungen werden gelesen…",
    ),
    (Key::OutputEncoderBackend, "Einstellungen für {name}."),
    (
        Key::EncoderWhyNvenc,
        "Videos werden von der NVIDIA-Grafikkarte mit NVENC in H.264 encodiert.",
    ),
    (
        Key::EncoderWhyCard,
        "Videos werden von der Grafikkarte von {vendor} in H.264 encodiert.",
    ),
    (
        Key::EncoderWhyOtherCard,
        "Videos werden von der Grafikkarte in H.264 encodiert.",
    ),
    (
        Key::EncoderWhyMicrosoft,
        "Videos werden vom Prozessor in H.264 encodiert.",
    ),
    (
        Key::EncoderWhyAv1,
        "Videos werden vom Prozessor in AV1 encodiert, in kleiner Größe.",
    ),
    (
        Key::EncoderWhyNoNvidia,
        "NVENC wird nicht genutzt: Es wurde keine NVIDIA-Grafikkarte gefunden.",
    ),
    (
        Key::EncoderWhyNvencNotOffered,
        "NVENC wird nicht genutzt: Die NVIDIA-Grafikkarte oder ihr Treiber bietet es nicht \
         an.",
    ),
    (
        Key::EncoderWhyNoHardware,
        "Keine andere Grafikkarte bietet einen H.264-Encoder.",
    ),
    (
        Key::EncoderWhyCardNoDevice,
        "Der Encoder der Grafikkarte von {vendor} wird nicht genutzt: Die Karte ließ sich \
         nicht öffnen.",
    ),
    (
        Key::EncoderWhyOtherCardNoDevice,
        "Der Encoder der Grafikkarte wird nicht genutzt: Die Karte ließ sich nicht öffnen.",
    ),
    (
        Key::EncoderWhyCardNotOpened,
        "Der Encoder der Grafikkarte von {vendor} wird nicht genutzt: Er ließ sich nicht \
         öffnen.",
    ),
    (
        Key::EncoderWhyOtherCardNotOpened,
        "Der Encoder der Grafikkarte wird nicht genutzt: Er ließ sich nicht öffnen.",
    ),
    (
        Key::EncoderWhyNoMicrosoft,
        "Dieses System hat keinen H.264-Software-Encoder.",
    ),
    (
        Key::EncoderWhyMicrosoftNotOpened,
        "Der H.264-Software-Encoder wird nicht genutzt: Er ließ sich nicht öffnen.",
    ),
    (
        Key::EncoderWhyChosenCardMissing,
        "Die unter Einstellungen > Erweitert gewählte Grafikkarte ist nicht da: Es gilt \
         die automatische Wahl.",
    ),
    (
        Key::EncoderWhyChosenCardNotNvidia,
        "NVENC wird nicht genutzt: Die unter Einstellungen > Erweitert gewählte \
         Grafikkarte ist nicht von NVIDIA.",
    ),
    (
        Key::EncoderWhyChosenCardNoEncoder,
        "Die unter Einstellungen > Erweitert gewählte Grafikkarte bietet keinen \
         H.264-Encoder.",
    ),
    (Key::OutputEncoderRate, "Ratenkontrolle"),
    (Key::OutputEncoderRateCbr, "Konstante Bitrate"),
    (Key::OutputEncoderRateVbr, "Variable Bitrate"),
    (Key::OutputEncoderRateCq, "Konstante Qualität"),
    (Key::OutputEncoderRateCqp, "Konstanter QP"),
    (
        Key::OutputEncoderRateHelp,
        "Eine konstante Bitrate passt zum Streamen, eine konstante Qualität zum Aufnehmen.",
    ),
    (Key::OutputEncoderBitrate, "Bitrate (kbit/s)"),
    (
        Key::OutputEncoderBitrateHelp,
        "Die Rate einer konstanten Bitrate oder der Durchschnitt einer variablen.",
    ),
    (Key::OutputEncoderPeak, "Spitze (kbit/s)"),
    (
        Key::OutputEncoderPeakHelp,
        "Der höchste Wert einer variablen Bitrate.",
    ),
    (
        Key::OutputEncoderPeakNotHeld,
        "Dieser Encoder folgt nur dem Durchschnitt; die Spitze hält er nicht ein.",
    ),
    (Key::OutputEncoderQuality, "Qualität"),
    (
        Key::OutputEncoderQualityHelp,
        "Von 0 bis 51: Niedriger ist besser und größer.",
    ),
    (Key::OutputEncoderKeyframe, "Keyframe-Intervall (s)"),
    (
        Key::OutputEncoderKeyframeHelp,
        "Streaming-Plattformen verlangen alle 2\u{a0}Sekunden einen Keyframe.",
    ),
    (Key::OutputEncoderBFrames, "B-Frames"),
    (
        Key::OutputEncoderBFramesHelp,
        "Bilder, die außer der Reihe gespeichert werden, bis {max}; 0 schaltet sie aus.",
    ),
    (
        Key::OutputEncoderNoBFrames,
        "Dieser Encoder erzeugt keine B-Frames.",
    ),
    (Key::OutputEncoderPreset, "Preset"),
    (Key::OutputEncoderPresetFastest, "Am schnellsten"),
    (Key::OutputEncoderPresetFast, "Schnell"),
    (Key::OutputEncoderPresetBalanced, "Ausgewogen"),
    (Key::OutputEncoderPresetQuality, "Qualität"),
    (Key::OutputEncoderPresetBest, "Am besten"),
    (
        Key::OutputEncoderPresetHelp,
        "Bei diesem Encoder: {parameters}.",
    ),
    (Key::OutputEncoderLowLatency, "Niedrige Latenz"),
    (
        Key::OutputEncoderLowLatencyHelp,
        "Jedes Bild geht früher raus.",
    ),
    (Key::OutputEncoderEmpty, "Geben Sie einen Wert ein."),
    (
        Key::OutputEncoderNotANumber,
        "Geben Sie eine ganze Zahl ein.",
    ),
    (
        Key::OutputEncoderRange,
        "Geben Sie eine Zahl von {min} bis {max} ein.",
    ),
    (
        Key::OutputEncoderNotOffered,
        "Dieser Encoder bietet diese Ratenkontrolle nicht.",
    ),
    (
        Key::OutputEncoderPeakBelow,
        "Die Spitze muss mindestens dem Durchschnitt entsprechen.",
    ),
    (
        Key::OutputEncoderSaved,
        "Die Encoder-Einstellungen wurden gespeichert.",
    ),
    (
        Key::OutputEncoderNotSaved,
        "Die Encoder-Einstellungen konnten nicht gespeichert werden: {reason}.",
    ),
];
