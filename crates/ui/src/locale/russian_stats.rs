//! The Russian texts of `english_stats.rs`.

use super::Key;

/// The keys of the media figures with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::StatsRender, "Рендеринг, p50 / p95 / p99"),
    (Key::StatsDropped, "Потерянные кадры"),
    (Key::StatsAudioUpload, "Звук и отправка"),
    (Key::StatsUploadByChannel, "Отправка по каналам"),
    (Key::StatsFrameTime, "Время кадра"),
    (Key::StatsCaptureToOutput, "От захвата до вывода"),
    (Key::StatsCaptureToPreview, "От захвата до предпросмотра"),
    (Key::StatsEncode, "Кодирование"),
    (Key::StatsLostCapture, "Захват"),
    (Key::StatsLostCanvas, "Холст"),
    (Key::StatsLostEncoder, "Кодировщик"),
    (Key::StatsLostNetwork, "Сеть"),
    (Key::StatsAudioUnderruns, "Провалы звука"),
    (Key::StatsUpload, "Отправка"),
    (Key::StatsQuantiles, "{p50} / {p95} / {p99}\u{a0}мс"),
    (Key::StatsMegabits, "{rate}\u{a0}Мбит/с"),
    (Key::StatsNoneLost, "Без потерь"),
    (Key::StatsLostOne, "Потерян один"),
    (
        Key::StatsLostMany,
        "{count:Потерян|Потеряно|Потеряно} {count}",
    ),
];
