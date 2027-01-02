//! The Spanish texts of `english_output.rs`.

use super::Key;

/// The keys of the encoder section with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::OutputCodecLabel, "Códec de grabación"),
    (Key::OutputCodecAutomatic, "Automático"),
    (
        Key::OutputCodecAutomaticHelp,
        "Recomendado: AV1, codificado por esta tarjeta gráfica. Mientras hay una transmisión o los \
         clips están activos, la grabación comparte su codificador, en H.264.",
    ),
    (Key::OutputCodecUsual, "Igual que la transmisión"),
    (
        Key::OutputCodecAv1Help,
        "Codificado en la tarjeta gráfica, aparte de la transmisión, sin fotogramas B.",
    ),
    (
        Key::OutputCodecNoAv1,
        "Esta tarjeta gráfica no codifica AV1: elige otro códec. Una GeForce RTX\u{a0}40 o \
         posterior sí lo hace.",
    ),
    (
        Key::OutputCodecVp9Help,
        "Codificado en el procesador, aparte de la transmisión: 1280×720 a 30\u{a0}fotogramas por \
         segundo como máximo.",
    ),
    (
        Key::OutputCodecNoVp9,
        "VP9 no se ofrece: este equipo no tiene codificador para él. Viene con Extensiones de \
         vídeo VP9, en Microsoft Store; vuelve a abrir Open Record cuando estén instaladas.",
    ),
    (
        Key::RemuxNotVp9,
        "Las grabaciones en VP9 no se convierten: Open Record no escribe VP9 en un MP4 clásico.",
    ),
    (Key::OutputEncoderSection, "Codificador de video"),
    (
        Key::OutputEncoderUnknown,
        "Esta versión no indica qué codificador graba, así que sus ajustes no se pueden definir \
         aquí.",
    ),
    (Key::OutputEncoderReading, "Leyendo los ajustes del codificador…"),
    (Key::OutputEncoderBackend, "Ajustes de {name}."),
    (Key::EncoderWhyNvenc, "La tarjeta gráfica NVIDIA codifica los videos en H.264, con NVENC."),
    (Key::EncoderWhyCard, "La tarjeta gráfica {vendor} codifica los videos en H.264."),
    (Key::EncoderWhyOtherCard, "La tarjeta gráfica codifica los videos en H.264."),
    (Key::EncoderWhyMicrosoft, "El procesador codifica los videos en H.264."),
    (Key::EncoderWhyAv1, "El procesador codifica los videos en AV1, en tamaño pequeño."),
    (Key::EncoderWhyNoNvidia, "NVENC no se usa: no se encontró ninguna tarjeta gráfica NVIDIA."),
    (
        Key::EncoderWhyNvencNotOffered,
        "NVENC no se usa: la tarjeta gráfica NVIDIA o su controlador no lo ofrece.",
    ),
    (Key::EncoderWhyNoHardware, "Ninguna otra tarjeta gráfica ofrece un codificador H.264."),
    (
        Key::EncoderWhyCardNoDevice,
        "No se usa el codificador de la tarjeta gráfica {vendor}: no se pudo abrir la tarjeta.",
    ),
    (
        Key::EncoderWhyOtherCardNoDevice,
        "No se usa el codificador de la tarjeta gráfica: no se pudo abrir la tarjeta.",
    ),
    (
        Key::EncoderWhyCardNotOpened,
        "No se usa el codificador de la tarjeta gráfica {vendor}: no se abrió.",
    ),
    (
        Key::EncoderWhyOtherCardNotOpened,
        "No se usa el codificador de la tarjeta gráfica: no se abrió.",
    ),
    (Key::EncoderWhyNoMicrosoft, "Este sistema no tiene un codificador H.264 por software."),
    (
        Key::EncoderWhyMicrosoftNotOpened,
        "No se usa el codificador H.264 por software: no se abrió.",
    ),
    (
        Key::EncoderWhyChosenCardMissing,
        "La tarjeta gráfica elegida en Ajustes > Avanzado no está: se usa la elección automática.",
    ),
    (
        Key::EncoderWhyChosenCardNotNvidia,
        "NVENC no se usa: la tarjeta gráfica elegida en Ajustes > Avanzado no es NVIDIA.",
    ),
    (
        Key::EncoderWhyChosenCardNoEncoder,
        "La tarjeta gráfica elegida en Ajustes > Avanzado no ofrece un codificador H.264.",
    ),
    (Key::OutputEncoderRate, "Control de tasa"),
    (Key::OutputEncoderRateCbr, "Tasa de bits constante"),
    (Key::OutputEncoderRateVbr, "Tasa de bits variable"),
    (Key::OutputEncoderRateCq, "Calidad constante"),
    (Key::OutputEncoderRateCqp, "QP constante"),
    (
        Key::OutputEncoderRateHelp,
        "Una tasa de bits constante conviene para transmitir; una calidad constante, para grabar.",
    ),
    (Key::OutputEncoderBitrate, "Tasa de bits (kbit/s)"),
    (
        Key::OutputEncoderBitrateHelp,
        "El valor de una tasa de bits constante, o la media de una variable.",
    ),
    (Key::OutputEncoderPeak, "Máximo (kbit/s)"),
    (Key::OutputEncoderPeakHelp, "El valor más alto de una tasa de bits variable."),
    (Key::OutputEncoderPeakNotHeld, "Este codificador solo sigue la media; no respeta el máximo."),
    (Key::OutputEncoderQuality, "Calidad"),
    (Key::OutputEncoderQualityHelp, "De 0 a 51: un valor más bajo es mejor y ocupa más."),
    (Key::OutputEncoderKeyframe, "Intervalo de fotogramas clave (s)"),
    (
        Key::OutputEncoderKeyframeHelp,
        "Las plataformas de transmisión piden un fotograma clave cada 2 segundos.",
    ),
    (Key::OutputEncoderBFrames, "Fotogramas B"),
    (
        Key::OutputEncoderBFramesHelp,
        "Imágenes guardadas fuera de orden, hasta {max}; 0 las desactiva.",
    ),
    (Key::OutputEncoderNoBFrames, "Este codificador no crea fotogramas B."),
    (Key::OutputEncoderPreset, "Preajuste"),
    (Key::OutputEncoderPresetFastest, "El más rápido"),
    (Key::OutputEncoderPresetFast, "Rápido"),
    (Key::OutputEncoderPresetBalanced, "Equilibrado"),
    (Key::OutputEncoderPresetQuality, "Calidad"),
    (Key::OutputEncoderPresetBest, "El mejor"),
    (Key::OutputEncoderPresetHelp, "En este codificador: {parameters}."),
    (Key::OutputEncoderLowLatency, "Baja latencia"),
    (Key::OutputEncoderLowLatencyHelp, "Cada imagen sale antes."),
    (Key::OutputEncoderEmpty, "Escribe un valor."),
    (Key::OutputEncoderNotANumber, "Escribe un número entero."),
    (Key::OutputEncoderRange, "Escribe un número de {min} a {max}."),
    (Key::OutputEncoderNotOffered, "Este codificador no ofrece este control de tasa."),
    (Key::OutputEncoderPeakBelow, "El máximo debe ser al menos igual a la media."),
    (Key::OutputEncoderSaved, "Se guardaron los ajustes del codificador."),
    (Key::OutputEncoderNotSaved, "No se pudieron guardar los ajustes del codificador: {reason}."),
];
