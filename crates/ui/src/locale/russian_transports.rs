//! The Russian texts of `english_transports.rs`.

use super::Key;

/// The keys of SRT and WHIP with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::TransportLatency, "Задержка (мс)"),
    (Key::TransportLatencyAutomatic, "Автоматически"),
    (
        Key::TransportLatencyHelp,
        "Сколько сервер ждёт повторной отправки потерянных пакетов. Оставьте пустым, чтобы было \
         {default}\u{a0}мс; при плохом соединении возьмите примерно четыре пинга.",
    ),
    (
        Key::TransportLatencyWrong,
        "Введите задержку от {min} до {max}\u{a0}мс или уберите её.",
    ),
    (
        Key::TransportSrtServer,
        "Запишите адрес как srt://сервер:порт. У SRT нет стандартного порта и нет пути.",
    ),
    (
        Key::TransportSrtKeyLength,
        "Для pbkeylen используйте 16, 24 или 32 либо уберите его.",
    ),
    (
        Key::TransportSrtMode,
        "Open Record сам вызывает сервер: используйте адрес без другого режима.",
    ),
    (
        Key::TransportSrtSecret,
        "Парольную фразу введите в её поле, а ID потока — в поле ключа, не здесь.",
    ),
    (
        Key::TransportSrtCarries,
        "SRT передаёт видео H.264 или HEVC и звук AAC. AV1 не проходит.",
    ),
    (
        Key::TransportCodec,
        "{protocol} не передаёт видео {codec}. Выберите другой видеокодек.",
    ),
    (
        Key::TransportWhipCarries,
        "WHIP передаёт видео H.264 и звук Opus. Оставьте B-кадры равными 0 в разделе «Настройки > \
         Вывод» и включите эту площадку до начала записи: её звук кодируется отдельно.",
    ),
];
