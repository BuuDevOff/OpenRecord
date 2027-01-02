//! The Russian texts of `english_hotkeys.rs`.

use super::Key;

/// The keys of the Hotkeys page and the shortcuts it lists with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::HotkeysProduction, "Студия"),
    (
        Key::HotkeysProductionScope,
        "В любом месте вкладки «Студия»",
    ),
    (Key::HotkeysScenes, "Сцены и источники"),
    (Key::HotkeysScenesScope, "Когда фокус на панели сцен"),
    (Key::HotkeysPreview, "Предпросмотр"),
    (
        Key::HotkeysPreviewScope,
        "После щелчка по холсту предпросмотра",
    ),
    (Key::HotkeysChat, "Открыть или закрыть чат"),
    (
        Key::HotkeysPerformance,
        "Открыть или закрыть панель производительности",
    ),
    (Key::HotkeysMixer, "Свернуть или развернуть микшер"),
    (
        Key::HotkeysClose,
        "Закрыть открытую панель или выйти из режима «Только предпросмотр»",
    ),
    (
        Key::HotkeysPreviewOnly,
        "Показать только предпросмотр или всю вкладку",
    ),
    (Key::HotkeysRecord, "Начать или остановить запись"),
    (
        Key::HotkeysStudioMode,
        "Включить или выключить режим студии",
    ),
    (
        Key::HotkeysTransition,
        "Отправить предпросмотр в программу в режиме студии",
    ),
    (
        Key::HotkeysSwap,
        "Поменять местами предпросмотр и программу в режиме студии",
    ),
    (
        Key::HotkeysCanvas,
        "Выбрать, на какие холсты действует переход: оба, ПК или мобильный",
    ),
    (
        Key::HotkeysSaveClip1,
        "Сохранить клип первой короткой длины",
    ),
    (
        Key::HotkeysSaveClip2,
        "Сохранить клип второй короткой длины",
    ),
    (
        Key::HotkeysSaveClip3,
        "Сохранить клип третьей короткой длины",
    ),
    (Key::HotkeysSaveClip, "Сохранить клип последних моментов"),
    (
        Key::HotkeysLibrary,
        "Открыть или закрыть библиотеку записей",
    ),
    (
        Key::HotkeysDelayOn,
        "Включить последнюю использованную мгновенную задержку",
    ),
    (Key::HotkeysDelayOff, "Выключить мгновенную задержку"),
    (
        Key::HotkeysDelayIncrease,
        "Увеличить задержку до следующего встроенного пресета",
    ),
    (
        Key::HotkeysDelayDecrease,
        "Уменьшить задержку до следующего встроенного пресета",
    ),
    (
        Key::HotkeysDelayPreset,
        "Применить следующий из ваших пресетов задержки",
    ),
    (
        Key::HotkeysDelayEmergency,
        "Экстренная защита: удерживать всё, что захватывается с этого момента",
    ),
    (
        Key::HotkeysDelayReturn,
        "Вернуться из мгновенной задержки в прямой эфир",
    ),
    (Key::HotkeysScene1, "Показать сцену 1 из списка"),
    (Key::HotkeysScene2, "Показать сцену 2 из списка"),
    (Key::HotkeysScene3, "Показать сцену 3 из списка"),
    (Key::HotkeysScene4, "Показать сцену 4 из списка"),
    (Key::HotkeysScene5, "Показать сцену 5 из списка"),
    (Key::HotkeysScene6, "Показать сцену 6 из списка"),
    (Key::HotkeysScene7, "Показать сцену 7 из списка"),
    (Key::HotkeysScene8, "Показать сцену 8 из списка"),
    (Key::HotkeysScene9, "Показать сцену 9 из списка"),
    (Key::HotkeysUndo, "Отменить последнее изменение сцен"),
    (Key::HotkeysRedo, "Вернуть последнее отменённое изменение"),
    (
        Key::HotkeysRename,
        "Переименовать сцену или источник в фокусе",
    ),
    (
        Key::HotkeysRemove,
        "Удалить сцену в фокусе или выбранные источники после подтверждения",
    ),
    (
        Key::HotkeysDuplicate,
        "Дублировать сцену или источник в фокусе",
    ),
    (Key::HotkeysRowMenu, "Открыть меню строки в фокусе"),
    (
        Key::HotkeysMoveUp,
        "Передвинуть сцену или источник в фокусе на строку вверх",
    ),
    (
        Key::HotkeysMoveDown,
        "Передвинуть сцену или источник в фокусе на строку вниз",
    ),
    (
        Key::HotkeysCancel,
        "Закрыть меню, поле имени или вопрос об удалении",
    ),
    (
        Key::HotkeysVisibility,
        "Показать или скрыть источник в фокусе",
    ),
    (
        Key::HotkeysLock,
        "Заблокировать или разблокировать источник в фокусе",
    ),
    (Key::HotkeysFit, "Вписать источник в фокусе в холст"),
    (
        Key::HotkeysResetTransform,
        "Сбросить положение, размер, поворот и обрезку источника в фокусе",
    ),
    (
        Key::HotkeysStopDrag,
        "Прервать перетаскивание и отменить его",
    ),
    (
        Key::HotkeysItemMenu,
        "Открыть меню выбранного элемента или холста",
    ),
    (
        Key::HotkeysItemVisibility,
        "Показать или скрыть выбранный элемент",
    ),
    (
        Key::HotkeysItemLock,
        "Заблокировать или разблокировать выбранный элемент",
    ),
    (Key::HotkeysItemFit, "Вписать выбранный элемент в холст"),
    (
        Key::HotkeysItemReset,
        "Сбросить положение, размер, поворот и обрезку выбранного элемента",
    ),
    (
        Key::HotkeysItemRemove,
        "Удалить выбранные элементы с их холста",
    ),
    (
        Key::HotkeysEditTransform,
        "Открыть или закрыть редактор трансформации в любом месте вкладки",
    ),
    (
        Key::HotkeysInspect,
        "Открыть инспектор выбранного источника в любом месте вкладки",
    ),
    (
        Key::HotkeysNudgeLeft,
        "Сдвинуть выбранный элемент на один пиксель влево",
    ),
    (
        Key::HotkeysNudgeRight,
        "Сдвинуть выбранный элемент на один пиксель вправо",
    ),
    (
        Key::HotkeysNudgeUp,
        "Сдвинуть выбранный элемент на один пиксель вверх",
    ),
    (
        Key::HotkeysNudgeDown,
        "Сдвинуть выбранный элемент на один пиксель вниз",
    ),
    (
        Key::HotkeysNudgeLeftFar,
        "Сдвинуть выбранный элемент на десять пикселей влево",
    ),
    (
        Key::HotkeysNudgeRightFar,
        "Сдвинуть выбранный элемент на десять пикселей вправо",
    ),
    (
        Key::HotkeysNudgeUpFar,
        "Сдвинуть выбранный элемент на десять пикселей вверх",
    ),
    (
        Key::HotkeysNudgeDownFar,
        "Сдвинуть выбранный элемент на десять пикселей вниз",
    ),
    (Key::HotkeysNoKeys, "нет клавиш"),
    (Key::HotkeysSavedNone, "«{action}» снова без клавиш."),
    (Key::HotkeysFixedScenes, "Эту клавишу изменить нельзя."),
    (
        Key::HotkeysFixedPreview,
        "Esc изменить нельзя; остальные клавиши ниже меняются в списке сцен и источников.",
    ),
    (
        Key::HotkeysMovesInLists,
        "{keys} перемещает по спискам. Добавьте Ctrl или Alt.",
    ),
    (
        Key::HotkeysMovesInListsMac,
        "{keys} перемещает по спискам. Добавьте Cmd, Control или Option.",
    ),
    (
        Key::HotkeysMixerKeys,
        "У микшера, патч-панели и матрицы маршрутизации свои клавиши.",
    ),
    (
        Key::HotkeysHeldByMixer,
        "{keys} остаётся за микшером, патч-панелью и матрицей маршрутизации. Выберите другие \
         клавиши.",
    ),
    (
        Key::HotkeysUnreadable,
        "{keys} нельзя сохранить как сочетание. Попробуйте другие клавиши.",
    ),
    (
        Key::HotkeysControlKey,
        "{keys} остаётся за элементами управления: Tab, Enter, Пробел, Esc, стрелки и клавиши \
         правки не назначаются.",
    ),
    (
        Key::HotkeysNeedsModifier,
        "{keys} будет мешать вводу текста. Добавьте Ctrl или Alt либо используйте функциональную \
         клавишу.",
    ),
    (
        Key::HotkeysNeedsModifierMac,
        "{keys} будет мешать вводу текста. Добавьте Cmd или Control либо используйте \
         функциональную клавишу.",
    ),
    (
        Key::HotkeysSystemKey,
        "{keys} принадлежит системе. Используйте Ctrl или Alt.",
    ),
    (
        Key::HotkeysTextEditing,
        "{keys} выделяет, копирует, вырезает или вставляет текст в полях. Попробуйте другие \
         клавиши.",
    ),
    (
        Key::HotkeysTaken,
        "{keys} уже занято: «{action}». Выберите другие клавиши или сначала измените то сочетание.",
    ),
    (
        Key::HotkeysTakenByPreset,
        "{keys} применяет ваш пресет задержки «{name}». Выберите другие клавиши или сначала \
         измените его на странице «Мгновенная задержка».",
    ),
    (Key::HotkeysRegistering, "Регистрация в системе…"),
    (
        Key::HotkeysUnfit,
        "{keys} не может работать в фоне, поэтому действует, только когда Open Record на переднем \
         плане. В фоне работает буква, цифра или F1–F24 вместе с Ctrl или Alt.",
    ),
    (
        Key::HotkeysWindowsKey,
        "В {keys} есть клавиша {key}, которую система оставляет себе, поэтому сочетание \
         действует, только когда Open Record на переднем плане.",
    ),
    (
        Key::HotkeysF12,
        "Windows оставляет F12 для отладчика, поэтому клавиша действует, только когда Open Record \
         на переднем плане. Выберите другие клавиши.",
    ),
    (
        Key::HotkeysHeldByOther,
        "{keys} использует другая программа, поэтому, пока она запущена, Open Record не получает \
         эти клавиши ни на переднем плане, ни в фоне. Выберите другие клавиши или закройте ту \
         программу.",
    ),
    (
        Key::HotkeysRefused,
        "Система отклонила {keys}, поэтому сочетание действует, только когда Open Record на \
         переднем плане.",
    ),
    (
        Key::HotkeysUnavailable,
        "Глобальные горячие клавиши здесь недоступны. Действует, только когда Open Record на \
         переднем плане.",
    ),
    (
        Key::HotkeysNeedsPermission,
        "Для глобальных горячих клавиш нужно разрешение. Действует, только когда Open Record на \
         переднем плане.",
    ),
    (
        Key::HotkeysBusy,
        "Глобальные горячие клавиши уже зарегистрированы. Действует, только когда Open Record на \
         переднем плане.",
    ),
    (
        Key::HotkeysNotRegistered,
        "Не удалось зарегистрировать глобальные горячие клавиши. Действует, только когда Open \
         Record на переднем плане.",
    ),
    (
        Key::HotkeysSwitchNotSaved,
        "Не удалось сохранить переключатель: {error}. Ничего не изменилось.",
    ),
    (Key::HotkeysOr, "или"),
    (Key::HotkeysSpoken, "{keys}: {action}"),
    (Key::HotkeysInBackground, "В фоне"),
    (
        Key::HotkeysPageHint,
        "{scope}. Нажмите «Изменить», затем новые клавиши.",
    ),
    (Key::HotkeysResetAll, "Сбросить все"),
    (
        Key::HotkeysResetAllName,
        "Вернуть всем сочетаниям вкладки «Студия» клавиши по умолчанию",
    ),
    (Key::HotkeysCancelRecording, "Отмена"),
    (Key::HotkeysChange, "Изменить"),
    (
        Key::HotkeysStopRecording,
        "Прекратить ввод клавиш для «{action}»",
    ),
    (
        Key::HotkeysChangeName,
        "Изменить клавиши для «{action}», сейчас {keys}",
    ),
    (Key::HotkeysReset, "Сбросить"),
    (
        Key::HotkeysResetName,
        "Вернуть «{action}» клавиши по умолчанию, {keys}",
    ),
    (
        Key::HotkeysBackgroundName,
        "«{action}» работает, когда Open Record в фоне",
    ),
    (
        Key::HotkeysPressName,
        "Нажмите новые клавиши для «{action}». Esc — отмена.",
    ),
    (Key::HotkeysPress, "Нажмите новые клавиши"),
    (Key::HotkeysSaved, "«{action}» теперь {keys}."),
    (Key::HotkeysSavedDefault, "«{action}» снова {keys}."),
    (
        Key::HotkeysAllDefault,
        "Всем сочетаниям возвращены клавиши по умолчанию.",
    ),
    (
        Key::HotkeysNotSaved,
        "Не удалось сохранить горячие клавиши: {error}. Ничего не изменилось.",
    ),
];
