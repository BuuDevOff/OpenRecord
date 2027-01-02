//! The Russian texts of `english_upload.rs`.

use super::Key;

/// The keys of the upload and the relay with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::DestinationPlainRtmp,
        "RTMP не шифруется: ключ потока может прочитать любой на пути. Выбирайте RTMPS, если \
         сервис его предлагает.",
    ),
    (Key::UploadSection, "Отправка и ретранслятор"),
    (
        Key::UploadUnavailable,
        "Отправку и ретранслятор нельзя настроить в этой сборке.",
    ),
    (Key::UploadReading, "Чтение настроек отправки…"),
    (
        Key::UploadReadFailed,
        "Не удалось прочитать настройки отправки: {reason}",
    ),
    (Key::UploadSpeed, "Скорость отправки (кбит/с)"),
    (
        Key::UploadSpeedHelp,
        "Кнопка «В эфир» предупредит, если трансляции нужно больше. Оставьте пустым, если не \
         знаете.",
    ),
    (
        Key::UploadSpeedNotANumber,
        "Введите целое число кбит/с или оставьте поле пустым.",
    ),
    (Key::UploadSpeedOutOfRange, "Введите число от 1 до {max}."),
    (Key::UploadSpeedSave, "Сохранить скорость"),
    (Key::UploadRelay, "Ретранслятор"),
    (
        Key::UploadRelayHelp,
        "Ваш собственный сервер получает трансляцию один раз и пересылает её на ваши каналы.",
    ),
    (Key::UploadRelayUrl, "Адрес ретранслятора"),
    (
        Key::UploadRelayUrlHelp,
        "Адрес rtmp:// или rtmps:// без ключа потока.",
    ),
    (
        Key::UploadRelayUrlRefused,
        "Этот адрес использовать нельзя: {reason}.",
    ),
    (Key::UploadRelayKeyField, "Ключ потока ретранслятора"),
    (
        Key::UploadRelayKeyNew,
        "Вставьте ключ потока ретранслятора, если он нужен",
    ),
    (
        Key::UploadRelayKeySaved,
        "Ключ сохранён; введите новый, чтобы заменить его",
    ),
    (
        Key::UploadRelaySwitch,
        "Вести трансляцию через ретранслятор",
    ),
    (
        Key::UploadRelaySwitchHelp,
        "Если выключено, трансляция отправляется напрямую на каждую включённую площадку.",
    ),
    (Key::UploadRelaySave, "Сохранить ретранслятор"),
    (Key::UploadRelayRemove, "Удалить ретранслятор"),
    (
        Key::UploadSaved,
        "Сохранено. Действует со следующего выхода в эфир.",
    ),
    (
        Key::UploadNotSaved,
        "Не удалось сохранить изменение: {reason}",
    ),
    (
        Key::SearchWordsUpload,
        "Пропускная способность, скорость, ретранслятор, рестрим, сервер",
    ),
];
