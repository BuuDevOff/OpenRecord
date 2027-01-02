//! The Russian texts of `english_notices.rs`.

use super::Key;

/// The keys of system notifications with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::NoticeCentre, "Уведомления"),
    (Key::NoticeCentreOneNew, "Уведомления, 1 новое"),
    (
        Key::NoticeCentreManyNew,
        "Уведомления, {count} {count:новое|новых|новых}",
    ),
    (
        Key::NoticeCentreOpens,
        "Открывает уведомления о событиях в фоне. {keys}.",
    ),
    (Key::NoticeHide, "Скрыть"),
    (Key::NoticeDismiss, "Убрать"),
    (Key::NoticeCopyDetails, "Копировать подробности"),
    (Key::NoticeCopied, "Скопировано"),
    (Key::NoticeClearAll, "Убрать все"),
    (Key::NoticeCentreClose, "Закрыть уведомления"),
    (
        Key::NoticeCentreEmpty,
        "Ничего нового. Здесь видно то, что происходит в фоне.",
    ),
    (Key::SystemNoticeReplaySaved, "Повтор сохранён"),
    (Key::SystemNoticeReplaySavedBody, "Он в папке записей."),
    (Key::SystemNoticeReplayFailed, "Повтор не сохранён"),
    (
        Key::SystemNoticeReplayFailedBody,
        "Причина указана в окне Open Record.",
    ),
    (Key::SystemNoticeRemuxDone, "Запись преобразована"),
    (
        Key::SystemNoticeRemuxDoneBody,
        "Преобразованная копия — в библиотеке записей.",
    ),
    (Key::SystemNoticeRemuxFailed, "Запись не преобразована"),
    (
        Key::SystemNoticeRemuxFailedBody,
        "Запись осталась прежней. Преобразуйте её в Библиотеке, чтобы узнать причину.",
    ),
    (
        Key::SystemNoticeTitleNotSet,
        "Название трансляции не задано",
    ),
    (
        Key::SystemNoticeTitleNotSetBody,
        "Трансляция продолжается. Подключите аккаунт снова в «Настройки > Аккаунты» или задайте \
         название на платформе.",
    ),
    (
        Key::SystemNoticeTitleNoBroadcastBody,
        "Трансляция продолжается. Неясно, какая трансляция открыта в аккаунте: задайте название \
         на платформе.",
    ),
    (
        Key::NotifyBroadcastNotOpened,
        "Трансляция не открыта: {channel} ({platform})",
    ),
    (
        Key::NotifyBroadcastNotOpenedOn,
        "Трансляция на {platform} не открыта",
    ),
    (Key::SystemNoticeBroadcastNotOpened, "Трансляция не открыта"),
    (
        Key::SystemNoticeBroadcastNotOpenedBody,
        "Поток отправляется, но зрители могут его ещё не видеть: откройте трансляцию на платформе.",
    ),
    (
        Key::SystemNoticeTitleRefusedBody,
        "Трансляция продолжается. Платформа отклонила название или категорию: проверьте их в \
         настройках.",
    ),
    (
        Key::SystemNoticeTitleUnreachableBody,
        "Трансляция продолжается. Платформа не ответила: задайте название на платформе.",
    ),
    (Key::SystemNoticeChannelDropped, "Канал в эфире отключился"),
    (
        Key::SystemNoticeChannelDroppedBody,
        "Open Record переподключает его или остановил. Причина — в уведомлении канала.",
    ),
    (
        Key::SystemNoticeLowSpace,
        "Запись остановлена: диск почти заполнен",
    ),
    (
        Key::SystemNoticeLowSpaceBody,
        "Освободите место на диске, прежде чем записывать снова.",
    ),
    (Key::SystemNoticeRecordingEnded, "Запись остановилась сама"),
    (
        Key::SystemNoticeRecordingWriteBody,
        "Не удалось записать файл. Проверьте папку записей и её диск, затем начните запись снова.",
    ),
    (
        Key::SystemNoticeRecordingStalledBody,
        "Диск перестал принимать данные. Трансляция продолжается. Записывайте на более быстрый \
         диск.",
    ),
    (
        Key::SystemNoticeRecordingPipelineBody,
        "Захват или кодировщик остановился. Записанное сохранено. Нажмите «Запись», чтобы \
         продолжить.",
    ),
    (
        Key::SystemNoticeSettingsAside,
        "Не удалось прочитать ваши настройки",
    ),
    (
        Key::SystemNoticeSettingsAsideBody,
        "Действуют значения по умолчанию. Снова выберите папку записей в настройках. Старый файл \
         сохранён отдельно.",
    ),
    (
        Key::SystemNoticeChannelsAside,
        "Не удалось прочитать ваши каналы",
    ),
    (
        Key::SystemNoticeChannelsAsideBody,
        "Список пуст. Добавьте каналы снова в «Настройки», «Площадки». Старый файл сохранён \
         отдельно.",
    ),
    (Key::SystemNoticeInputMissing, "Звуковое устройство пропало"),
    (
        Key::SystemNoticeInputMissingBody,
        "Запись или трансляция идёт без него. Подключите его или откройте «Настройки», «Звук».",
    ),
    (Key::SystemNoticeInputBack, "Звуковое устройство вернулось"),
    (
        Key::SystemNoticeInputBackBody,
        "Оно снова записывается или транслируется. Пропущенное останется тишиной.",
    ),
    (Key::SystemNoticeNoSound, "Запись или трансляция без звука"),
    (
        Key::SystemNoticeNoSoundBody,
        "Идёт только изображение. Остановите, откройте «Настройки», «Звук» и начните снова.",
    ),
    (Key::SystemNoticeNothingHeard, "Звука пока нет"),
    (
        Key::SystemNoticeNothingHeardBody,
        "В записи или трансляции пока тишина. Если звук должен быть, откройте «Настройки», «Звук».",
    ),
    (Key::NotifyInputMissing, "Нет звука с входа {input}"),
    (Key::NotifyInputBack, "Звук с входа {input} вернулся"),
    (
        Key::SystemNoticeAudioAside,
        "Не удалось прочитать ваши настройки звука",
    ),
    (
        Key::SystemNoticeAudioAsideBody,
        "Действуют дорожки и входы по умолчанию. Задайте свои в «Настройки», «Звук». Старый файл \
         сохранён отдельно.",
    ),
    (
        Key::SettingsNewsNewer,
        "Ваши настройки — из более новой версии",
    ),
    (
        Key::SettingsNewsNewerBody,
        "Изменения пропадут при выходе. Обновите Open Record, чтобы вернуть свои настройки.",
    ),
    (
        Key::SettingsNewsNotOpened,
        "Не удалось открыть ваши настройки",
    ),
    (
        Key::SettingsNewsNotOpenedBody,
        "Изменения пропадут при выходе. Выйдите, немного подождите и снова запустите Open Record.",
    ),
    (Key::SettingsNewsScenes, "Не удалось открыть ваши сцены"),
    (
        Key::SettingsNewsScenesBody,
        "Они сохранены и видны в меню коллекций. Если их сохранил более новый Open Record, \
         обновите приложение.",
    ),
    (Key::SettingsNewsImported, "Настройки импортированы"),
    (
        Key::SettingsNewsImportedBody,
        "Проверьте папки, устройства и ключи потока. Заменённые файлы сохранены.",
    ),
    (Key::SettingsNewsReset, "Настройки сброшены"),
    (
        Key::SettingsNewsResetBody,
        "Снова действуют значения по умолчанию. Заменённые файлы сохранены.",
    ),
    (
        Key::SettingsNewsKeysLeftBody,
        "Не удалось удалить некоторые ключи потока. Удалите их в системном хранилище учётных \
         данных.",
    ),
    (Key::SettingsNewsUnchanged, "Ваши настройки не изменились"),
    (
        Key::SettingsNewsUnreadableBody,
        "Ожидавший импорт или сброс повреждён. Повторите его в «Настройки», «Дополнительно».",
    ),
    (
        Key::SettingsNewsPreparedNewerBody,
        "Ожидающий импорт или сброс подготовлен более новой версией. Обновите Open Record, чтобы \
         применить его.",
    ),
    (
        Key::SettingsNewsWaitsBody,
        "Не удалось применить импорт или сброс. Open Record повторит попытку при следующем \
         запуске.",
    ),
    (
        Key::HotkeyOpensNotifications,
        "{keys} открывает и закрывает уведомления. Выберите другие клавиши.",
    ),
    (Key::SystemNoticeDelayClip, "Непоказанное сохранено"),
    (
        Key::SystemNoticeDelayClipBody,
        "То, чего не увидели зрители задержанной трансляции, — в папке записей.",
    ),
    (
        Key::SystemNoticeDelayClipFailed,
        "Непоказанное не сохранено",
    ),
    (
        Key::SystemNoticeDelayClipFailedBody,
        "Не удалось записать файл. Проверьте папку записей и свободное место на диске.",
    ),
    (Key::SystemNoticeClipsNear, "Клипы почти достигли предела"),
    (
        Key::SystemNoticeClipsNearBody,
        "Следующие клипы отправят самые старые в корзину. Избранные останутся. Предел задаётся в \
         настройках.",
    ),
    (Key::SystemNoticeClipsRemoved, "Старые клипы перемещены"),
    (
        Key::SystemNoticeClipsRemovedBody,
        "Клипы заняли больше места, чем разрешено. Самые старые — в корзине.",
    ),
    (Key::SystemNoticeClipsNotRemoved, "Клипы превысили предел"),
    (
        Key::SystemNoticeClipsNotRemovedBody,
        "Ни один не удалось переместить в корзину. Удалите часть в Библиотеке или измените предел.",
    ),
    (
        Key::NotifyTitleNotSet,
        "Название не задано: {channel} ({platform})",
    ),
    (Key::NotifyTitleNotSetOn, "Название на {platform} не задано"),
    (Key::GeneralNotifications, "Уведомления"),
    (
        Key::GeneralSystemNotices,
        "Показывать системные уведомления",
    ),
    (
        Key::GeneralSystemNoticesName,
        "Показывать системные уведомления, когда Open Record не на переднем плане",
    ),
    (
        Key::GeneralSystemNoticesHelp,
        "Сохранённый повтор, отключившийся канал, пропавшее устройство или остановившаяся запись, \
         пока Open Record в фоне.",
    ),
    (
        Key::GeneralSystemNoticesUnavailable,
        "Эта копия не может показывать системные уведомления: она установлена не установщиком \
         Open Record или уведомления выключены в настройках системы. Они видны только в окне.",
    ),
    (
        Key::GeneralSystemNoticesNotSaved,
        "Не удалось сохранить настройку уведомлений: {reason}",
    ),
    (
        Key::GeneralSystemNoticesRefused,
        "Уведомления Open Record выключены в настройках системы: они видны только в окне.",
    ),
    (Key::GeneralSystemNoticesOpen, "Открыть настройки системы"),
];
