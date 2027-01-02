//! The Russian texts of `english_output.rs`.

use super::Key;

/// The keys of the encoder section with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::OutputCodecLabel, "Кодек записи"),
    (Key::OutputCodecAutomatic, "Автоматически"),
    (
        Key::OutputCodecAutomaticHelp,
        "Рекомендуется: AV1, кодирует эта видеокарта. Пока идут трансляция или клипы, запись \
         использует их кодировщик, в H.264.",
    ),
    (Key::OutputCodecUsual, "Как у трансляции"),
    (
        Key::OutputCodecAv1Help,
        "Кодируется на видеокарте, отдельно от трансляции, без B-кадров.",
    ),
    (
        Key::OutputCodecNoAv1,
        "Эта видеокарта не кодирует AV1: выберите другой кодек. Его кодирует GeForce RTX 40 или \
         новее.",
    ),
    (
        Key::OutputCodecVp9Help,
        "Кодируется на процессоре, отдельно от трансляции: не больше 1280×720 при 30\u{a0}кадр/с.",
    ),
    (
        Key::OutputCodecNoVp9,
        "VP9 не предлагается: на этом компьютере нет такого кодировщика. Он входит в расширения \
         VP9 Video Extensions из Microsoft Store; после их установки перезапустите Open Record.",
    ),
    (
        Key::RemuxNotVp9,
        "Записи в VP9 не преобразуются: Open Record не записывает VP9 в обычный MP4.",
    ),
    (Key::OutputEncoderSection, "Видеокодировщик"),
    (
        Key::OutputEncoderUnknown,
        "Эта сборка не сообщает, какой кодировщик ведёт запись, поэтому настроить его здесь \
         нельзя.",
    ),
    (Key::OutputEncoderReading, "Чтение настроек кодировщика…"),
    (Key::OutputEncoderBackend, "Настройки для {name}."),
    (
        Key::EncoderWhyNvenc,
        "Видео кодируется в H.264 видеокартой NVIDIA, через NVENC.",
    ),
    (
        Key::EncoderWhyCard,
        "Видео кодируется в H.264 видеокартой {vendor}.",
    ),
    (
        Key::EncoderWhyOtherCard,
        "Видео кодируется в H.264 видеокартой.",
    ),
    (
        Key::EncoderWhyMicrosoft,
        "Видео кодируется в H.264 на процессоре.",
    ),
    (
        Key::EncoderWhyAv1,
        "Видео кодируется в AV1 на процессоре, в небольшом размере.",
    ),
    (
        Key::EncoderWhyNoNvidia,
        "NVENC не используется: видеокарта NVIDIA не найдена.",
    ),
    (
        Key::EncoderWhyNvencNotOffered,
        "NVENC не используется: его не предлагает видеокарта NVIDIA или её драйвер.",
    ),
    (
        Key::EncoderWhyNoHardware,
        "Ни одна другая видеокарта не предлагает кодировщик H.264.",
    ),
    (
        Key::EncoderWhyCardNoDevice,
        "Кодировщик видеокарты {vendor} не используется: не удалось открыть карту.",
    ),
    (
        Key::EncoderWhyOtherCardNoDevice,
        "Кодировщик видеокарты не используется: не удалось открыть карту.",
    ),
    (
        Key::EncoderWhyCardNotOpened,
        "Кодировщик видеокарты {vendor} не используется: он не открылся.",
    ),
    (
        Key::EncoderWhyOtherCardNotOpened,
        "Кодировщик видеокарты не используется: он не открылся.",
    ),
    (
        Key::EncoderWhyNoMicrosoft,
        "В этой системе нет программного кодировщика H.264.",
    ),
    (
        Key::EncoderWhyMicrosoftNotOpened,
        "Программный кодировщик H.264 не используется: он не открылся.",
    ),
    (
        Key::EncoderWhyChosenCardMissing,
        "Видеокарты, выбранной в разделе «Настройки > Дополнительно», нет: действует \
         автоматический выбор.",
    ),
    (
        Key::EncoderWhyChosenCardNotNvidia,
        "NVENC не используется: видеокарта, выбранная в разделе «Настройки > Дополнительно», не \
         от NVIDIA.",
    ),
    (
        Key::EncoderWhyChosenCardNoEncoder,
        "Видеокарта, выбранная в разделе «Настройки > Дополнительно», не предлагает кодировщик \
         H.264.",
    ),
    (Key::OutputEncoderRate, "Управление битрейтом"),
    (Key::OutputEncoderRateCbr, "Постоянный битрейт"),
    (Key::OutputEncoderRateVbr, "Переменный битрейт"),
    (Key::OutputEncoderRateCq, "Постоянное качество"),
    (Key::OutputEncoderRateCqp, "Постоянный QP"),
    (
        Key::OutputEncoderRateHelp,
        "Постоянный битрейт подходит для трансляции, постоянное качество — для записи.",
    ),
    (Key::OutputEncoderBitrate, "Битрейт (кбит/с)"),
    (
        Key::OutputEncoderBitrateHelp,
        "Значение постоянного битрейта или среднее для переменного.",
    ),
    (Key::OutputEncoderPeak, "Пик (кбит/с)"),
    (
        Key::OutputEncoderPeakHelp,
        "Наибольшее значение переменного битрейта.",
    ),
    (
        Key::OutputEncoderPeakNotHeld,
        "Этот кодировщик соблюдает только среднее значение, а не пик.",
    ),
    (Key::OutputEncoderQuality, "Качество"),
    (
        Key::OutputEncoderQualityHelp,
        "От 0 до 51: чем меньше, тем лучше и больше файл.",
    ),
    (Key::OutputEncoderKeyframe, "Интервал ключевых кадров (с)"),
    (
        Key::OutputEncoderKeyframeHelp,
        "Платформам трансляций нужен ключевой кадр каждые 2 секунды.",
    ),
    (Key::OutputEncoderBFrames, "B-кадры"),
    (
        Key::OutputEncoderBFramesHelp,
        "Кадры, которые хранятся не по порядку, до {max}; 0 их отключает.",
    ),
    (
        Key::OutputEncoderNoBFrames,
        "Этот кодировщик не создаёт B-кадры.",
    ),
    (Key::OutputEncoderPreset, "Пресет"),
    (Key::OutputEncoderPresetFastest, "Самый быстрый"),
    (Key::OutputEncoderPresetFast, "Быстрый"),
    (Key::OutputEncoderPresetBalanced, "Средний"),
    (Key::OutputEncoderPresetQuality, "Качество"),
    (Key::OutputEncoderPresetBest, "Наилучший"),
    (
        Key::OutputEncoderPresetHelp,
        "На этом кодировщике: {parameters}.",
    ),
    (Key::OutputEncoderLowLatency, "Низкая задержка"),
    (
        Key::OutputEncoderLowLatencyHelp,
        "Каждый кадр уходит быстрее.",
    ),
    (Key::OutputEncoderEmpty, "Введите значение."),
    (Key::OutputEncoderNotANumber, "Введите целое число."),
    (Key::OutputEncoderRange, "Введите число от {min} до {max}."),
    (
        Key::OutputEncoderNotOffered,
        "Этот кодировщик не поддерживает такое управление битрейтом.",
    ),
    (
        Key::OutputEncoderPeakBelow,
        "Пик должен быть не меньше среднего.",
    ),
    (Key::OutputEncoderSaved, "Настройки кодировщика сохранены."),
    (
        Key::OutputEncoderNotSaved,
        "Не удалось сохранить настройки кодировщика: {reason}.",
    ),
];
