//! The Russian texts of `english_plugins.rs`.

use super::Key;

/// The keys of the Plugins page with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CategoryPlugins, "Плагины"),
    (
        Key::CategoryPluginsSummary,
        "Установленные плагины, что им разрешено и работают ли они.",
    ),
    (
        Key::PluginsUnavailable,
        "Плагины использовать нельзя: не удалось открыть или прочитать папку данных внутри папки \
         настроек. Open Record повторит попытку при следующем запуске.",
    ),
    (Key::PluginsInstalled, "Установленные плагины"),
    (Key::PluginsReading, "Чтение установленных плагинов…"),
    (Key::PluginsNone, "Плагины не установлены."),
    (
        Key::PluginsNotRead,
        "Не удалось прочитать установленные плагины из папки плагинов.",
    ),
    (Key::PluginsBy, "{publisher}, версия {version}"),
    (
        Key::PluginsRunsAsProgram,
        "Работает как приложение на этом компьютере, с вашими правами.",
    ),
    (
        Key::PluginsRunsSandboxed,
        "Работает в песочнице внутри Open Record.",
    ),
    (
        Key::PluginsRunsAsScript,
        "Скрипт. Работает в песочнице, только с разрешениями, указанными ниже.",
    ),
    (
        Key::PluginsRunsOnTheCard,
        "Работает на вашей видеокарте, проверяется Open Record",
    ),
    (
        Key::PluginsRollback,
        "Версия {version} сохранена, к ней можно вернуться.",
    ),
    (Key::PluginsPermissions, "Разрешения"),
    (Key::PluginsNoPermissions, "Разрешений нет."),
    (Key::PluginsStateOff, "Выключен"),
    (
        Key::PluginsStateNotStarted,
        "Включён, запустится при следующем обычном запуске",
    ),
    (Key::PluginsStateStarting, "Запускается"),
    (Key::PluginsStateRunning, "Работает"),
    (
        Key::PluginsStateFaulted,
        "Остановлен, скоро запустится снова (остановок за 10 минут: {faults})",
    ),
    (
        Key::PluginsStateQuarantined,
        "Выключен после 4 остановок за 10 минут",
    ),
    (Key::PluginsSizeBytes, "{count} {count:байт|байта|байт}"),
    (Key::PluginsSizeKib, "{count}\u{a0}КиБ"),
    (Key::PluginsSizeMib, "{count}\u{a0}МиБ"),
    (Key::PluginsSizeGib, "{count}\u{a0}ГиБ"),
    (
        Key::PluginsConsentReadScenes,
        "Видеть ваши сцены и то, какая из них в эфире",
    ),
    (Key::PluginsConsentSwitchScenes, "Переключать сцену в эфире"),
    (
        Key::PluginsConsentReadOutputState,
        "Видеть, идёт ли запись или трансляция, и их статистику",
    ),
    (
        Key::PluginsConsentControlOutputs,
        "Начинать и останавливать ваши записи и трансляции",
    ),
    (Key::PluginsConsentReadChat, "Читать сообщения вашего чата"),
    (
        Key::PluginsConsentSendChat,
        "Отправлять сообщения в чат от вашего имени",
    ),
    (Key::PluginsConsentNotify, "Показывать уведомления"),
    (
        Key::PluginsConsentStorage,
        "Хранить до {size} собственных данных",
    ),
    (
        Key::PluginsConsentVideoSource,
        "Предоставлять источник видео",
    ),
    (
        Key::PluginsConsentAudioSource,
        "Предоставлять источник звука",
    ),
    (Key::PluginsConsentAudioEffect, "Обрабатывать звук дорожки"),
    (
        Key::PluginsConsentVideoFilter,
        "Обрабатывать видео источника",
    ),
    (
        Key::PluginsConsentStreamOutput,
        "Получать вашу трансляцию, изображение и звук, и отправлять её в другое место",
    ),
    (
        Key::PluginsConsentReadViewers,
        "Видеть, сколько человек смотрит ваши трансляции",
    ),
    (
        Key::PluginsConsentGpuFilter,
        "Менять изображение источника на вашей видеокарте, не видя его",
    ),
    (
        Key::PluginsConsentAudioAnalysis,
        "Узнавать уровень, частоты и форму волны ваших звуков, до 60 раз в секунду. По ним видно, \
         когда кто-то говорит, а плагин, который сохранил бы всё, мог бы восстановить \
         приблизительную копию звука.",
    ),
    (
        Key::PluginsConsentRunsAsProgram,
        "Этот плагин работает как приложение на этом компьютере, с вашими правами. Он может \
         читать и изменять ваши файлы и пользоваться сетью. Устанавливайте его, только если \
         доверяете издателю.",
    ),
    (
        Key::PluginsConsentRunsSandboxed,
        "Этот плагин работает в песочнице: ему доступно только то, что указано выше. Он не может \
         читать ваши файлы и пользоваться сетью.",
    ),
    (
        Key::PluginsConsentCheckBox,
        "Я понимаю и хочу это разрешить",
    ),
    (Key::PluginsTurnOn, "Включить…"),
    (Key::PluginsTurnOff, "Выключить"),
    (Key::PluginsTurningOn, "Включение…"),
    (Key::PluginsTurningOff, "Выключение…"),
    (Key::PluginsConsentTitle, "Разрешить {name} работать?"),
    (Key::PluginsConsentIntro, "{name} от {publisher} сможет:"),
    (Key::PluginsConsentNothing, "Он не запрашивает разрешений."),
    (Key::PluginsConsentAllow, "Разрешить и включить"),
    (Key::PluginsConsentCancel, "Отмена"),
    (
        Key::PluginsNotTurnedOn,
        "Не удалось включить {name}: {reason}",
    ),
    (
        Key::PluginsNotTurnedOff,
        "Не удалось выключить {name}: {reason}",
    ),
    (
        Key::PluginsWhyUntrusted,
        "его пакет не подписан ключом, которому вы доверяете.",
    ),
    (
        Key::PluginsWhyDamaged,
        "его файлы изменились после установки.",
    ),
    (Key::PluginsWhyInvalid, "это не плагин Open Record."),
    (
        Key::PluginsWhyIncompatible,
        "ему нужна другая версия Open Record.",
    ),
    (Key::PluginsWhyWrongSystem, "он не работает в этой системе."),
    (
        Key::PluginsWhyNotGranted,
        "ему нужны разрешения, которых вы не дали для этой версии. Установите его снова из файла, \
         чтобы их дать.",
    ),
    (Key::PluginsWhyNotInstalled, "он больше не установлен."),
    (
        Key::PluginsWhyStorage,
        "не удалось прочитать или записать папку плагинов.",
    ),
    (
        Key::PluginsWhyNoScriptHost,
        "нет компонента, который выполняет скрипты. Установите Open Record заново.",
    ),
    (Key::PluginsNoticeStopped, "{name} неожиданно остановился"),
    (
        Key::PluginsNoticeStoppedBody,
        "Open Record скоро запустит его снова.",
    ),
    (
        Key::PluginsNoticeStoppedWhy,
        "Плагин сообщил об ошибке: {reason}\nOpen Record скоро запустит его снова.",
    ),
    (Key::PluginsNoticeTurnedOff, "{name} выключен"),
    (
        Key::PluginsNoticeTurnedOffBody,
        "Он остановился 4 раза за 10 минут. Включите его снова в разделе «Настройки > Плагины».",
    ),
    (
        Key::PluginsNoticeTurnedOffWhy,
        "Он остановился 4 раза за 10 минут с такой ошибкой: {reason}\nВключите его снова в \
         разделе «Настройки > Плагины».",
    ),
    (Key::PluginsNoticeNotStarted, "Не удалось запустить {name}"),
    (Key::PluginsNoticeNotStartedBody, "Он выключен: {reason}"),
    (
        Key::PluginsWhyUnsigned,
        "он не подписан, поэтому за его файлы никто не ручается.",
    ),
    (Key::PluginsWhyRevoked, "реестр отозвал эту версию."),
    (
        Key::PluginsWhyNewerFormat,
        "его пакет в более новом формате, для которого нужна более новая версия Open Record.",
    ),
    (Key::PluginsInstallTitle, "Установить плагин"),
    (
        Key::PluginsInstallBody,
        "Выберите файл .orplugin или openrecord-plugin.json в папке плагина. Перед установкой вы \
         увидите, что он запрашивает.",
    ),
    (
        Key::PluginsInstallNoTrust,
        "Вы пока не доверяете ни одному издателю: перед установкой любого плагина появится \
         предупреждение. Чтобы доверять издателю, добавьте его ключ в plugin-trust.json в папке \
         плагинов и перезапустите Open Record.",
    ),
    (
        Key::PluginsTrustUnreadable,
        "Не удалось прочитать файл plugin-trust.json в папке плагинов, поэтому доверенных \
         издателей нет и все плагины отклоняются. Исправьте файл и снова запустите Open Record. \
         Каждый ключ — 64 шестнадцатеричные цифры в нижнем регистре, указанные один раз.",
    ),
    (
        Key::MarketplaceTrustUnreadable,
        "Не удалось прочитать список тех, кому вы доверяете",
    ),
    (Key::PluginsInstallButton, "Установить из файла…"),
    (Key::PluginsOpenFolder, "Открыть папку плагинов"),
    (Key::PluginsInstallPick, "Проверить"),
    (Key::PluginsInstallChecking, "Проверка плагина…"),
    (Key::PluginsInstalling, "Установка…"),
    (
        Key::PluginsInstallNoDialog,
        "Ничего не установлено: окно выбора файла не открылось.",
    ),
    (Key::PluginsReviewNew, "Установить {name}?"),
    (
        Key::PluginsReviewUpdate,
        "Обновить {name} с версии {from} до {version}?",
    ),
    (
        Key::PluginsReviewRepair,
        "Установить {name} {version} заново?",
    ),
    (
        Key::PluginsReviewOlder,
        "Заменить {name} {from} более старой версией {version}?",
    ),
    (Key::PluginsReviewIdentifier, "Идентификатор: {id}"),
    (
        Key::PluginsReviewSignedByPublisher,
        "Подписан ключом, которому вы доверяете, под именем {signer}.",
    ),
    (
        Key::PluginsReviewSignedRegistry,
        "Подписан и есть в реестре.",
    ),
    (
        Key::PluginsReviewUnsigned,
        "Не подписан: за него никто не ручается.",
    ),
    (
        Key::PluginsReviewUnknownKey,
        "Подписан неизвестным ключом: за него никто не ручается.",
    ),
    (
        Key::PluginsReviewUnvouched,
        "Этот плагин никто не проверял, и он может быть вредоносным. Устанавливайте его, только \
         если знаете, откуда он.",
    ),
    (
        Key::PluginsReviewUnvouchedBox,
        "Я понимаю риск и хочу его установить",
    ),
    (Key::PluginsReviewAdded, "{permission} (новое)"),
    (
        Key::PluginsReviewStaysOff,
        "Он устанавливается выключенным. Включите его в списке ниже.",
    ),
    (
        Key::PluginsStoppedFirst,
        "Он включён: сначала он остановится, затем запустится снова.",
    ),
    (Key::PluginsReviewAllow, "Разрешить и установить"),
    (Key::PluginsDoneInstalled, "{name} {version} установлен."),
    (
        Key::PluginsDoneInstalledOn,
        "{name} {version} установлен и снова запускается.",
    ),
    (Key::PluginsNotInstalled, "Ничего не установлено: {reason}"),
    (
        Key::PluginsNotInstalledOther,
        "Ничего не установлено: этот файл для {other}, а не для {name}.",
    ),
    (
        Key::PluginsWhyPackageUntrusted,
        "его подпись не соответствует файлам, или реестр закрепил его идентификатор за другим \
         издателем.",
    ),
    (
        Key::PluginsWhyPackageDamaged,
        "какой-то файл в нём пропал, добавлен или изменён после подписания.",
    ),
    (
        Key::PluginsWhyPackageInvalid,
        "это не плагин Open Record. Выберите файл с расширением .orplugin или \
         openrecord-plugin.json в папке плагина.",
    ),
    (Key::PluginsUpdateButton, "Обновить из файла…"),
    (Key::PluginsRollBackButton, "Вернуться к {version}…"),
    (Key::PluginsRollBackTitle, "Вернуться к {name} {version}?"),
    (
        Key::PluginsRollBackBody,
        "Версия {current} будет удалена. Если версии {version} нужно разрешение, которого не \
         запрашивала {current}, плагин останется выключенным.",
    ),
    (Key::PluginsRollBackConfirm, "Вернуться"),
    (Key::PluginsRollingBack, "Возврат…"),
    (
        Key::PluginsDoneRolledBack,
        "{name} возвращён к версии {version}.",
    ),
    (
        Key::PluginsRolledBackOff,
        "{name} возвращён к прежней версии и остаётся выключенным: ему нужно разрешение, которого \
         не запрашивала удалённая версия. Установите его из файла, чтобы дать это разрешение.",
    ),
    (
        Key::PluginsNotRolledBack,
        "Не удалось вернуть {name} к прежней версии: {reason}",
    ),
    (
        Key::PluginsFilesUnreadable,
        "{id} установлен, но его файлы не удаётся прочитать. Установите его снова из файла или \
         удалите.",
    ),
    (Key::PluginsUninstallButton, "Удалить…"),
    (Key::PluginsUninstallTitle, "Удалить {name}?"),
    (
        Key::PluginsUninstallBody,
        "Его файлы удаляются из папки плагинов. Папка, из которой вы его установили, не \
         затрагивается.",
    ),
    (
        Key::PluginsUninstallStops,
        "Он включён: сначала он остановится.",
    ),
    (Key::PluginsUninstallData, "Удалить и сохранённые им данные"),
    (Key::PluginsUninstallConfirm, "Удалить"),
    (Key::PluginsUninstalling, "Удаление…"),
    (
        Key::PluginsDoneUninstalled,
        "{name} удалён. Сохранённые им данные остались.",
    ),
    (
        Key::PluginsDoneUninstalledData,
        "{name} удалён вместе с сохранёнными им данными.",
    ),
    (
        Key::PluginsNotUninstalled,
        "Не удалось полностью удалить {name}: {reason}",
    ),
    (Key::PluginsNewsTitle, "Новости вашего реестра"),
    (
        Key::PluginsNewsNone,
        "В последнем прочитанном списке нет обновлений для ваших плагинов, и ни один не отозван.",
    ),
    (
        Key::PluginsNewsUpdate,
        "Доступен {name} {version}. У вас версия {from}.",
    ),
    (
        Key::PluginsNewsWithdrawn,
        "Реестр отозвал {name} {version}. Open Record выключил его, и включить эту версию снова \
         нельзя.",
    ),
    (Key::PluginsNewsCheck, "Проверить обновления"),
    (
        Key::SearchWordsPlugins,
        "Расширения, дополнения, разрешения, издатель, установить, обновить, вернуть версию, \
         удалить",
    ),
];
