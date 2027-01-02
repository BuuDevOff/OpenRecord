//! The Russian texts of `english_delay_control.rs`.

use super::Key;

/// The keys of the quick control with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::DelayQuickOff, "Задержка выключена"),
    (Key::DelayQuickReady, "Задержка, {delay}"),
    (Key::DelayQuickBuilding, "Накопление, осталось {left}"),
    (Key::DelayQuickBuildingUntimed, "Накопление"),
    (Key::DelayQuickProtected, "Защищено, {delay}"),
    (Key::DelayQuickProtectedTo, "Защищено, {delay} → {target}"),
    (Key::DelayQuickPartly, "Частично защищено, {delay}"),
    (Key::DelayQuickLowering, "Снижение до {delay}"),
    (Key::DelayQuickReturning, "Возврат в прямой эфир"),
    (Key::DelayQuickReconnecting, "Переподключение"),
    (Key::DelayQuickStopping, "Остановка"),
    (
        Key::DelayQuickCatchingUp,
        "Снижение до {delay}, осталось около {left}",
    ),
    (Key::DelayQuickFinishing, "Завершение, осталось {left}"),
    (Key::DelayQuickDegraded, "Ухудшено"),
    (
        Key::DelayQuickSuspended,
        "Приостановлено: запасных вариантов нет",
    ),
    (Key::DelayQuickStorageLost, "Ухудшено: нет хранилища"),
    (Key::DelayQuickNotProtected, "Не защищено"),
    (Key::DelayQuickProtectionOff, "Защита выключена"),
    (
        Key::DelayQuickProtectionRequested,
        "Защита ещё не действует",
    ),
    (Key::DelayQuickProtectionActive, "Защита действует"),
    (
        Key::DelayQuickProtectionPartly,
        "Защита действует только на каналах с задержкой",
    ),
    (
        Key::DelayQuickProtectionViolated,
        "Защита нарушена: предохранитель от утечки удержал пакет",
    ),
    (
        Key::DelayQuickDetail,
        "Текущая задержка {current}, цель {target}",
    ),
    (
        Key::DelayQuickSentence,
        "{name}: {state}. {detail}. {protection}.",
    ),
    (Key::DelayQuickEach, "Задержка по каналам"),
    (Key::DelayQuickMinutes, "{minutes}\u{a0}мин"),
    (
        Key::DelayQuickMinutesSeconds,
        "{minutes}\u{a0}мин {seconds}\u{a0}с",
    ),
    (Key::DelayPanelClose, "Закрыть мгновенную задержку"),
    (Key::DelayPanelField, "Задержка в секундах"),
    (Key::DelayPanelSeconds, "сек"),
    (Key::DelayPanelSlider, "Задержка"),
    (Key::DelayPanelCommon, "Частые значения"),
    (Key::DelayPanelApplyTo, "Применить к"),
    (Key::DelayPanelAll, "Все каналы"),
    (Key::DelayPanelOne, "По одному каналу"),
    (Key::DelayPanelNoDelay, "без задержки"),
    (Key::DelayPanelChannelOff, "выключен"),
    (
        Key::DelayPanelRelay,
        "Все каналы: ретранслятор даёт им одинаковую задержку.",
    ),
    (
        Key::DelayPanelNoChannel,
        "Каналов пока нет. Задержка подействует на те, что вы добавите.",
    ),
    (
        Key::DelayPanelAllDelay,
        "Все каналы выходят с задержкой {delay}.",
    ),
    (Key::DelayPanelAllLive, "Все каналы выходят без задержки."),
    (
        Key::DelayPanelEach,
        "У каждого канала своя задержка. Выбранная здесь подействует на все.",
    ),
    (
        Key::DelayPanelOneDelay,
        "{name} выходит с задержкой {delay}.",
    ),
    (Key::DelayPanelOneLive, "{name} выходит без задержки."),
    (Key::DelayPanelPlays, "{name} отстаёт на {delay}."),
    (
        Key::DelayPanelGoing,
        "{name} отстаёт на {current}, переход к {delay}.",
    ),
    (Key::DelayPanelLiveNow, "{name} в эфире без задержки."),
    (
        Key::DelayPanelSuspended,
        "Канал {name} приостановлен до конца трансляции.",
    ),
    (
        Key::DelayPanelNotInStream,
        "{name} не участвует в этой трансляции: сейчас его задержку изменить нельзя.",
    ),
    (
        Key::DelayPanelRaised,
        "Соревновательная защита держит не меньше {delay}.",
    ),
    (
        Key::DelayPanelBelow,
        "Это меньше минимума соревновательной защиты: {delay}.",
    ),
    (
        Key::DelayPanelEnter,
        "Нажмите Enter, чтобы применить {delay}.",
    ),
    (Key::DelayPanelRelease, "Отпустите, чтобы применить."),
    (Key::DelayPanelSending, "Применение задержки…"),
    (
        Key::DelayPanelQuestion,
        "Снизить задержку до {delay}? Канал: {name}. Защита заметно уменьшится.",
    ),
    (Key::DelayPanelMore, "Ещё"),
    (Key::DelayQuickPresetOff, "Выключено"),
    (Key::DelayQuickLowerSection, "Когда задержка снижается"),
    (Key::DelayQuickGradual, "Постепенно"),
    (Key::DelayQuickSaveSkipped, "Сохранить пропущенное"),
    (Key::DelayQuickStopSection, "Остановить трансляцию"),
    (Key::DelayQuickFinish, "Показать накопленное и остановить"),
    (
        Key::DelayQuickSaveAndStop,
        "Остановить сейчас и сохранить накопленное",
    ),
    (
        Key::DelayQuickFinishChannel,
        "{name}: показать накопленное и остановить",
    ),
    (
        Key::DelayQuickSaveChannel,
        "{name}: остановить сейчас и сохранить накопленное",
    ),
    (Key::DelayQuickReturnToLive, "Вернуться в прямой эфир"),
    (Key::DelayQuickEmergency, "Экстренная защита"),
    (
        Key::DelayQuickQuestion,
        "Снизить задержку до {delay}? Защита заметно уменьшится.",
    ),
    (Key::DelayQuickKeep, "Оставить задержку"),
    (Key::DelayQuickLower, "Снизить"),
    (
        Key::DelayQuickUnavailable,
        "Мгновенная задержка не работает в этой сборке.",
    ),
    (Key::DelayQuickRefused, "Не применено: {reason}"),
    (
        Key::DelayQuickNoDelay,
        "Сначала выберите задержку: ни одна ещё не использовалась.",
    ),
    (Key::DelayQuickHeldBack, "Экстренно: всё удержано"),
    (
        Key::DelayQuickLiveChannels,
        "Каналы в прямом эфире без задержки: {count}.",
    ),
    (
        Key::DelayQuickBelowMinimum,
        "Публичные каналы ниже минимума соревновательной защиты: {count}.",
    ),
    (
        Key::DelayQuickChannelsSuspended,
        "Каналы приостановлены, чтобы ничего не ушло раньше времени: {count}. Завершите \
         трансляцию и выйдите в эфир снова, чтобы их вернуть.",
    ),
];
