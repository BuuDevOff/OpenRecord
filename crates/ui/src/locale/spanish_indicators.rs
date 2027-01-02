//! The Spanish texts of `english_indicators.rs`.

use super::Key;

/// The keys of the indicators with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::IndicatorNameEncoder, "codificador"),
    (Key::IndicatorNameMemory, "memoria"),
    (Key::IndicatorNameVram, "memoria de video"),
    (Key::IndicatorNameDropped, "fotogramas perdidos"),
    (Key::IndicatorNameDisk, "disco"),
    (Key::IndicatorSpoken, "{name} {value}"),
    (Key::IndicatorSpokenHigh, "{name} {value}, nivel alto"),
    (Key::IndicatorSpokenVeryHigh, "{name} {value}, nivel muy alto"),
    (Key::IndicatorJoin, "{first}; {second}"),
    (Key::IndicatorReadout, "Open Record usa {figures}. Muestra los detalles."),
    (Key::IndicatorAlsoHigh, "También alto: {figures}."),
    (Key::IndicatorCaptionEncoder, "Cod"),
    (Key::IndicatorCaptionDropped, "Pérdidas"),
    (Key::IndicatorCaptionDisk, "Disco"),
    (Key::IndicatorProcessor, "el procesador"),
    (Key::IndicatorBusiestEngine, "su motor más ocupado"),
    (
        Key::IndicatorBusyVeryHigh,
        "{label}: {what} está al {system} en total; es probable que se pierdan fotogramas. Cierra \
         otras aplicaciones o baja los ajustes de salida.",
    ),
    (
        Key::IndicatorBusyHigh,
        "{label}: {what} está al {system} en total; se pueden perder fotogramas. Cierra otras \
         aplicaciones o baja los ajustes de salida.",
    ),
    (Key::IndicatorBusyBoth, "{label}: Open Record usa {value}; {what} está al {system} en total."),
    (Key::IndicatorBusyOwn, "{label}: Open Record usa {value}."),
    (Key::IndicatorBusySystem, "{label}: {what} está al {system} en total."),
    (Key::IndicatorUnmeasured, "{label}: sin medir."),
    (Key::IndicatorMemoryInUse, "{used} de {total} en uso en este equipo"),
    (
        Key::IndicatorMemoryFull,
        "Memoria: {in_use}, casi toda; el sistema puede ir más lento. Cierra otras aplicaciones.",
    ),
    (Key::IndicatorMemoryBoth, "Memoria: Open Record usa {value}; {in_use}."),
    (Key::IndicatorMemoryOwn, "Memoria: Open Record usa {value}."),
    (Key::IndicatorMemorySystem, "Memoria: {in_use}."),
    (Key::IndicatorMemoryUnmeasured, "Memoria: sin medir."),
    (Key::IndicatorVramUses, "Memoria de video: Open Record usa {value}."),
    (Key::IndicatorVramUnmeasured, "Memoria de video: sin medir."),
    (Key::IndicatorEncoder, "Codificador: ocupado al {value}."),
    (
        Key::IndicatorEncoderHigh,
        "Codificador: ocupado al {value}; se pueden perder fotogramas. Baja la resolución, los \
         fotogramas por segundo o el preajuste del codificador.",
    ),
    (Key::IndicatorNoFrame, "ningún fotograma"),
    (Key::IndicatorOneFrame, "{count}\u{a0}fotograma"),
    (Key::IndicatorFrames, "{count}\u{a0}fotogramas"),
    (Key::IndicatorDropped, "Perdidos: {counted} desde que empezaron las salidas{share}."),
    (
        Key::IndicatorDroppedRising,
        "Perdidos: {counted} desde que empezaron las salidas{share}, y se siguen perdiendo. Cierra \
         otras aplicaciones o baja los ajustes de salida.",
    ),
    (
        Key::IndicatorDroppedMany,
        "Perdidos: {counted} desde que empezaron las salidas{share}, muchos ahora mismo. Cierra \
         otras aplicaciones o baja los ajustes de salida.",
    ),
    (Key::IndicatorDiskAmple, "Disco: {value} libres donde se escribe la grabación."),
    (
        Key::IndicatorDiskLow,
        "Disco: {value} libres donde se escribe la grabación, es poco; la grabación se detiene \
         antes de que el disco se llene.",
    ),
    (
        Key::IndicatorDiskCritical,
        "Disco: {value} libres, por debajo del límite de parada; la grabación se detiene y \
         conserva su archivo.",
    ),
];
