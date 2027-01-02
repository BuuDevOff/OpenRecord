//! The Russian texts of `english_marketplace.rs`.

use super::Key;

/// The keys of the registry's list with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::MarketplaceBrowseTitle, "Плагины из реестра"),
    (Key::MarketplaceSearch, "Поиск плагинов"),
    (Key::MarketplaceCategory, "Категория"),
    (Key::MarketplaceAll, "Все"),
    (Key::MarketplaceRead, "Прочитать список"),
    (Key::MarketplaceRefresh, "Обновить список"),
    (Key::MarketplaceReading, "Чтение списка из реестра…"),
    (
        Key::MarketplaceNeverRead,
        "Список ещё не прочитан. Open Record подключается к реестру, только когда вы нажимаете \
         кнопку.",
    ),
    (
        Key::MarketplaceExpired,
        "Этот список устарел. Обновите его, прежде чем устанавливать плагин.",
    ),
    (Key::MarketplaceEmpty, "В реестре нет плагинов."),
    (
        Key::MarketplaceNothingFound,
        "Под этот поиск и категорию не подходит ни один плагин.",
    ),
    (
        Key::MarketplaceMore,
        "Подходит ещё {count} {count:плагин|плагина|плагинов}. Уточните поиск, чтобы их увидеть.",
    ),
    (Key::MarketplaceAsks, "Разрешения: {list}"),
    (Key::MarketplaceAskStorage, "Хранить собственные данные"),
    (
        Key::MarketplaceAskUnknown,
        "{word} (неизвестно этой версии)",
    ),
    (Key::MarketplaceAdded, "Добавлено вами"),
    (
        Key::MarketplaceAddedBody,
        "Вы добавили эти плагины командой «or plugin add». Реестр их не проверял. Чтобы убрать \
         плагин из списка, используйте «or plugin delete».",
    ),
    (
        Key::MarketplaceAddedFailed,
        "Не удалось прочитать пакет {name} там, откуда вы его добавили, или это уже другой файл. \
         Добавьте его снова командой «or plugin add».",
    ),
    (Key::MarketplaceInstall, "Установить…"),
    (Key::MarketplaceInstallName, "Установить {name} {version}"),
    (Key::MarketplaceUpdate, "Обновить до {version}…"),
    (
        Key::MarketplaceUpdateName,
        "Обновить {name} с {from} до {version}",
    ),
    (Key::MarketplaceInstalled, "Установлен"),
    (Key::MarketplaceDownloading, "Скачивание {name}…"),
    (
        Key::MarketplaceWhyOffline,
        "Реестр недоступен. Проверьте подключение и повторите попытку.",
    ),
    (
        Key::MarketplaceWhyNotSetUp,
        "Чтобы установить плагин, сначала нужно прочитать список.",
    ),
    (
        Key::MarketplaceWhyUntrusted,
        "Список реестра не подписан ключом, которому доверяет Open Record, поэтому он отклонён.",
    ),
    (
        Key::MarketplaceWhyUnreadable,
        "Не удаётся прочитать ответ реестра. Ничего не изменено.",
    ),
    (
        Key::MarketplaceWhyNewer,
        "Для списка реестра нужна более новая версия Open Record.",
    ),
    (
        Key::MarketplaceWhyOutOfDate,
        "Список реестра устарел, поэтому он отклонён.",
    ),
    (
        Key::MarketplaceWhyNotOffered,
        "Реестр больше не предлагает эту версию. Обновите список.",
    ),
    (
        Key::MarketplaceWhyStorage,
        "Не удалось записать файлы реестра на этот компьютер.",
    ),
    (Key::MarketplaceManage, "На этом компьютере"),
    (
        Key::MarketplaceManageBody,
        "В разделе «Настройки > Плагины» видно, какие плагины установлены и что каждому \
         разрешено; там их можно обновить, вернуть к прежней версии, удалить или установить \
         плагин из своих файлов. Чтобы добавить на эту страницу плагин с GitHub или из папки, \
         выполните в терминале команду «or plugin add».",
    ),
    (Key::MarketplaceDiscover, "Обзор"),
    (Key::MarketplaceMine, "Мои плагины"),
    (Key::MarketplaceTrending, "В тренде"),
    (Key::MarketplaceFresh, "Новые"),
    (Key::MarketplaceUpdated, "Недавно обновлённые"),
    (Key::MarketplaceFeatured, "Рекомендуемые"),
    (Key::MarketplaceAllPlugins, "Все плагины"),
    (Key::MarketplaceResults, "Результаты"),
    (Key::MarketplaceDetails, "Подробнее"),
    (Key::MarketplaceDetailsName, "Подробнее о {name}"),
    (Key::MarketplaceBack, "Назад"),
    (
        Key::MarketplaceDownloads,
        "{count} {count:скачивание|скачивания|скачиваний}",
    ),
    (Key::MarketplaceDownloadOne, "1 скачивание"),
    (Key::MarketplaceVersion, "Версия {version}"),
    (Key::MarketplacePermissions, "Разрешения"),
    (Key::MarketplacePictures, "Изображения"),
    (Key::MarketplaceBefore, "Назад в ряду «{row}»"),
    (Key::MarketplaceAfter, "Вперёд в ряду «{row}»"),
    (
        Key::MarketplaceStart,
        "Найдите плагины для своих сцен и трансляций",
    ),
    (
        Key::MarketplaceNoneMine,
        "На этом компьютере пока нет установленных плагинов.",
    ),
    (Key::MarketplaceUnchecked, "Реестр не проверял этот плагин."),
];
