//! The Russian texts of `english_setup.rs`.

use super::Key;

/// The keys of the installer with their text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SetupInstall, "Установить Open Record"),
    (Key::SetupUpdate, "Обновить Open Record"),
    (Key::SetupReinstall, "Переустановить Open Record"),
    (Key::SetupVersion, "Версия {version}"),
    (
        Key::SetupVersionReplaces,
        "Версия {version} вместо {installed}",
    ),
    (Key::SetupCamera, "Виртуальная камера"),
    (
        Key::SetupCameraHelp,
        "Показывает вашу сцену как веб-камеру в звонках и других программах.",
    ),
    (Key::SetupCameraNeeds, "Требуется Windows 11."),
    (Key::SetupDesktop, "Ярлык на рабочем столе"),
    (
        Key::SetupPermission,
        "Windows один раз запросит разрешение. Ваши настройки и записи останутся.",
    ),
    (Key::SetupInstalling, "Установка Open Record…"),
    (Key::SetupUninstalling, "Удаление Open Record…"),
    (Key::SetupInstalled, "Open Record установлен"),
    (Key::SetupInstalledHelp, "Вы найдёте его в меню «Пуск»."),
    (
        Key::SetupInstalledNoCamera,
        "Не удалось настроить виртуальную камеру. Её можно включить позже в Open Record.",
    ),
    (Key::SetupUninstall, "Удалить Open Record"),
    (
        Key::SetupUninstallHelp,
        "Программа, её ярлыки и виртуальная камера будут удалены. Ваши настройки и записи \
         останутся.",
    ),
    (Key::SetupUninstalled, "Open Record удалён"),
    (
        Key::SetupUninstalledHelp,
        "Ваши настройки и записи остались на этом компьютере.",
    ),
    (
        Key::SetupUninstalledCamera,
        "Не удалось удалить виртуальную камеру.",
    ),
    (Key::SetupNotInstalled, "Open Record не установлен"),
    (Key::SetupNotUninstalled, "Open Record не удалён"),
    (
        Key::SetupRunning,
        "Open Record открыт. Закройте его и повторите попытку.",
    ),
    (
        Key::SetupCameraInUse,
        "Виртуальную камеру использует другая программа. Закройте её и повторите попытку.",
    ),
    (
        Key::SetupNoSpace,
        "На диске недостаточно места. Освободите место и повторите попытку.",
    ),
    (
        Key::SetupDeclined,
        "Windows не получила вашего разрешения, поэтому ничего не изменилось.",
    ),
    (
        Key::SetupFailed,
        "Windows отклонила изменение. Перезагрузите компьютер и повторите попытку.",
    ),
    (Key::SetupStepTerms, "Условия"),
    (Key::SetupTerms, "Условия использования"),
    (Key::SetupTermsTestTitle, "Тестовая версия"),
    (
        Key::SetupTermsAlpha,
        "Это альфа-версия на стадии тестирования: функций может не хватать, они могут меняться \
         или не работать.",
    ),
    (
        Key::SetupTermsBeta,
        "Это бета-версия на стадии тестирования: функции ещё могут меняться или не работать.",
    ),
    (Key::SetupTermsAsIsTitle, "Предоставляется как есть"),
    (
        Key::SetupTermsAsIs,
        "Open Record бесплатен и распространяется по лицензии MIT, без каких-либо гарантий. В \
         пределах, допустимых законом, авторы не отвечают за потери, например за утрату записи.",
    ),
    (Key::SetupTermsUseTitle, "Что вы записываете"),
    (
        Key::SetupTermsUse,
        "Вы отвечаете за то, что записываете и транслируете: за согласие людей, авторские права и \
         правила платформ.",
    ),
    (Key::SetupTermsSentTitle, "Отчёты и статистика"),
    (
        Key::SetupTermsSent,
        "При первом запуске Open Record спросит, можно ли отправлять отчёты о сбоях и статистику. \
         Без вашего согласия ничего не отправляется.",
    ),
    (
        Key::SetupTermsSentTest,
        "Этой тестовой версии нужны ваши отчёты о сбоях и статистика. Она спросит об этом при \
         первом запуске: без вашего согласия ничего не отправляется, и она не откроется.",
    ),
    (Key::SetupTermsDataTitle, "Ваши данные"),
    (
        Key::SetupTermsData,
        "Мы никогда не отправляем ваше имя, ключи, файлы и то, что вы записываете. Ваш IP-адрес \
         не хранится. Отчёты удаляются через 90 дней, статистика — через 25 месяцев.",
    ),
    (Key::SetupTermsMore, "Посмотреть всё, что отправляется"),
    (Key::SetupTermsAccept, "Принять и продолжить"),
    (Key::SetupUpdating, "Обновление Open Record…"),
    (
        Key::SetupUpdatingHelp,
        "Open Record сам откроется снова. Ответьте «Да» на запрос Windows.",
    ),
    (Key::SetupActionInstall, "Установить"),
    (Key::SetupActionUninstall, "Удалить"),
    (Key::SetupActionOpen, "Открыть программу"),
    (Key::SetupActionRetry, "Повторить"),
    (Key::SetupActionCancel, "Отмена"),
    (Key::SetupActionClose, "Закрыть"),
    (
        Key::SetupTagline,
        "Записи, трансляции и клипы из одной студии.",
    ),
    (Key::SetupStepChoose, "Ваш выбор"),
    (Key::SetupStepInstall, "Установка"),
    (Key::SetupStepReady, "Готово"),
    (
        Key::SetupWorkingHelp,
        "Это займёт несколько секунд. Ответьте «Да» на запрос Windows.",
    ),
    (
        Key::SetupNext,
        "При первом запуске Open Record поможет вам:",
    ),
    (Key::SetupNextTheme, "Выбрать тему"),
    (Key::SetupNextTour, "Освоиться в студии"),
    (Key::SetupNextChannels, "Добавить каналы"),
    (Key::SetupPlace, "Установить в"),
    (Key::SetupPlaceHint, "Папка, например D:\\Apps"),
    (Key::SetupPlaceBrowse, "Обзор…"),
    (Key::SetupPlaceChoose, "Выбрать"),
    (Key::SetupPlaceFinal, "Open Record будет в {folder}"),
    (
        Key::SetupPlaceRoom,
        "Требуется {needs}. Свободно {free} на {disk}",
    ),
    (Key::SetupPlaceNeeds, "Требуется {needs}."),
    (
        Key::SetupPlaceShort,
        "На {disk} недостаточно места: Open Record требуется {needs}, свободно {free}.",
    ),
    (
        Key::SetupPlaceNoWindow,
        "Windows не открыла окно выбора папки. Введите папку в поле.",
    ),
    (
        Key::SetupPlaceWritten,
        "Введите полный путь к папке на диске этого компьютера, например D:\\Apps.",
    ),
    (
        Key::SetupPlaceTooLong,
        "Путь слишком длинный. Выберите папку ближе к корню диска.",
    ),
    (
        Key::SetupPlaceDisk,
        "Это не встроенный диск этого компьютера. Сетевые, съёмные и виртуальные диски не \
         подходят.",
    ),
    (
        Key::SetupPlaceFileSystem,
        "Этот диск не хранит, кому разрешено менять файлы. Выберите диск с NTFS.",
    ),
    (
        Key::SetupPlaceProtected,
        "В папку Windows и в папки учётных записей ничего не устанавливается. Выберите другую \
         папку.",
    ),
    (
        Key::SetupPlaceLink,
        "Путь проходит через ссылку или сокращённое имя. Введите настоящий путь к папке.",
    ),
    (
        Key::SetupPlaceOpen,
        "Программы без прав администратора могут изменить эту папку или папку выше. Выберите \
         корень диска, например D:\\, или папку, которую могут менять только администраторы.",
    ),
    (
        Key::SetupPlaceTaken,
        "В этой папке есть что-то другое. Выберите пустую или ещё не созданную папку.",
    ),
    (Key::SetupActionChoose, "Выбрать другую папку"),
];
