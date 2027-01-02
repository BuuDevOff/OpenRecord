//! The Russian texts of `english_backup.rs`.

use super::Key;

/// The keys of the settings backup with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::BackupTitle, "Резервная копия настроек"),
    (
        Key::BackupIntro,
        "Экспорт сохраняет настройки в один файл, который можно импортировать здесь или на другом \
         компьютере. Импорт и сброс вступают в силу при следующем запуске Open Record, а копия \
         каждого заменённого файла остаётся рядом.",
    ),
    (
        Key::BackupImportQuestion,
        "Импортировать эти настройки? Они вступят в силу при следующем запуске Open Record.",
    ),
    (
        Key::BackupResetQuestion,
        "Сбросить все настройки к значениям по умолчанию при следующем запуске Open Record? Копия \
         каждого файла настроек останется рядом, а ключи потока ваших площадок будут удалены из \
         хранилища учётных данных.",
    ),
    (
        Key::BackupExportFailed,
        "Не удалось экспортировать настройки. {why}",
    ),
    (
        Key::BackupImportFailed,
        "Не удалось импортировать настройки. {why}",
    ),
    (
        Key::BackupResetFailed,
        "Не удалось сбросить настройки. {why}",
    ),
    (
        Key::BackupCancelFailed,
        "Не удалось отменить изменение, ожидающее следующего запуска. {why}",
    ),
    (Key::BackupNoDialog, "Окно выбора файла не открылось."),
    (Key::BackupListLast, "{first} и {last}"),
    (Key::BackupPreferences, "параметры"),
    (Key::BackupWorkspace, "расположение «Студии»"),
    (Key::BackupScenes, "сцены"),
    (Key::BackupCollections, "коллекции сцен"),
    (Key::BackupAudio, "маршрутизация звука"),
    (Key::BackupDestinations, "площадки"),
    (
        Key::BackupSecrets,
        "Ключи потока, токены входа и парольные фразы SRT никогда не включаются: они остаются в \
         хранилище учётных данных этого компьютера. Плагины и добавленные вами регистрации входа \
         тоже не включаются. Адреса браузерных источников, сетевых потоков и сетевых звуков \
         включаются так, как были введены, вместе с личными токенами в них: делитесь файлом \
         осторожно.",
    ),
    (Key::BackupExported, "Настройки экспортированы: {files}."),
    (
        Key::BackupExportedNoKeys,
        "Площадки сохранены в нём без ключей потока.",
    ),
    (
        Key::BackupLeftOut,
        "Пропущено, так как эта сборка не может это прочитать: {files}.",
    ),
    (
        Key::BackupReplaces,
        "Будет заменено: {files}; копии текущих файлов сохранятся.",
    ),
    (Key::BackupAdds, "Добавится: {files}."),
    (Key::BackupLeaves, "Без изменений: {files}."),
    (
        Key::BackupOneKeyless,
        "1 площадка приходит без ключа потока. На компьютере, с которого сделан экспорт, ключ \
         найдётся снова, если площадка с тех пор не менялась; на другом добавьте его заново.",
    ),
    (
        Key::BackupManyKeyless,
        "{count} {count:площадка приходит|площадки приходят|площадок приходят} без ключей потока. \
         На компьютере, с которого сделан экспорт, найдутся ключи тех, что с тех пор не менялись; \
         на другом добавьте каждый ключ заново.",
    ),
    (
        Key::BackupOneKeyDeleted,
        "1 из ваших площадок отличается или отсутствует в этом файле: её сохранённые ключ потока \
         и вход будут удалены с этого компьютера.",
    ),
    (
        Key::BackupManyKeysDeleted,
        "Ваши площадки, которые отличаются или отсутствуют в этом файле: {count}. Их сохранённые \
         ключи потока и входы будут удалены с этого компьютера.",
    ),
    (
        Key::BackupImportWaiting,
        "Ожидает импорт ({files}): он вступит в силу при следующем запуске Open Record.",
    ),
    (
        Key::BackupResetWaiting,
        "Ожидает сброс: при следующем запуске Open Record настройки вернутся к значениям по \
         умолчанию.",
    ),
    (
        Key::BackupCancelled,
        "Отменено: при следующем запуске ничего не изменится.",
    ),
    (Key::BackupImport, "Импортировать"),
    (Key::BackupExporting, "Экспорт…"),
    (Key::BackupExport, "Экспортировать настройки…"),
    (Key::BackupChecking, "Проверка…"),
    (Key::BackupImportSettings, "Импортировать настройки…"),
    (Key::BackupResetting, "Сброс…"),
    (Key::BackupResetAsk, "Сбросить по умолчанию…"),
    (Key::BackupCancelImport, "Отменить импорт"),
    (Key::BackupCancelReset, "Отменить сброс"),
    (Key::BackupReset, "Сбросить"),
    (Key::BackupCancel, "Отмена"),
    (
        Key::BackupWhyUnavailable,
        "Резервная копия настроек недоступна в этой сборке.",
    ),
    (Key::BackupWhyUnreadable, "Не удалось прочитать файл."),
    (
        Key::BackupWhyNotArchive,
        "Этот файл не является архивом настроек Open Record.",
    ),
    (
        Key::BackupWhyTooLarge,
        "Этот файл больше {max}\u{a0}МиБ, поэтому это не архив настроек, который может прочитать \
         эта сборка.",
    ),
    (
        Key::BackupWhyNewer,
        "Этот архив создан более новой версией Open Record (формат {found}; эта сборка читает \
         формат {supported}). Обновите Open Record, чтобы импортировать его.",
    ),
    (Key::BackupWhyDamaged, "Этот архив настроек повреждён."),
    (Key::BackupWhyEmpty, "В этом архиве нет настроек."),
    (
        Key::BackupWhyNewerFile,
        "Часть архива сохранена более новой версией Open Record: {file}. Обновите Open Record, \
         чтобы импортировать его.",
    ),
    (
        Key::BackupWhyUnsupportedFile,
        "Часть архива — в формате, который эта сборка не читает: {file}.",
    ),
    (
        Key::BackupWhyDamagedFile,
        "Часть архива повреждена: {file}.",
    ),
    (
        Key::BackupWhyNothing,
        "Сохранённых настроек для экспорта пока нет.",
    ),
    (
        Key::BackupWhySettings,
        "Не удалось прочитать папку настроек.",
    ),
    (
        Key::BackupWhyInside,
        "Выберите для архива папку вне папки настроек.",
    ),
    (Key::BackupWhyUnwritable, "Не удалось записать файл."),
];
