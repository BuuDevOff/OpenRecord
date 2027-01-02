//! The Russian texts of `english_service.rs`.

use super::Key;

/// The keys of the sentences the services say through their ports with their Russian text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::ServiceImportingAndExportingScenesIsNot,
        "Импорт и экспорт сцен недоступны в этой сборке.",
    ),
    (
        Key::ServiceTheProgramViewIsNotAvailable,
        "Просмотр «Программы» недоступен в этой сборке.",
    ),
    (
        Key::ServiceThePreviewIsNotAvailableIn,
        "Предпросмотр недоступен в этой сборке.",
    ),
    (
        Key::ServiceTheVirtualCameraIsNotAvailable,
        "Виртуальная камера пока недоступна в этой сборке.",
    ),
    (
        Key::ServiceTheDisplaysCannotBePicturedIn,
        "Эта сборка не может показать изображение экранов.",
    ),
    (
        Key::ServiceRecordingIsNotAvailableInThis,
        "Запись недоступна в этой сборке.",
    ),
    (
        Key::ServiceStreamingIsNotAvailableInThis,
        "Трансляция недоступна в этой сборке.",
    ),
    (
        Key::ServiceRecoveryIsNotAvailableInThis,
        "Восстановление недоступно в этой сборке.",
    ),
    (
        Key::ServiceAudioIsNotAvailableInThis,
        "Звук недоступен в этой сборке.",
    ),
    (
        Key::ServiceProjectorsAreNotAvailableInThis,
        "Проекторы недоступны в этой сборке.",
    ),
    (
        Key::ServiceEffectPresetsCannotBeExportedOr,
        "Пресеты эффектов нельзя экспортировать или импортировать в этой сборке.",
    ),
    (
        Key::ServiceChoosingARecordingsFolderIsNot,
        "Выбор папки записей недоступен в этой сборке.",
    ),
    (
        Key::ServiceSettingsAreNotSavedInThis,
        "В этом сеансе настройки не сохраняются, поэтому их нельзя экспортировать, импортировать \
         или сбросить.",
    ),
    (
        Key::ServiceNoStreamRunsSetADelay,
        "Трансляция не идёт: задайте задержку до выхода в эфир, чтобы защитить её с самого начала.",
    ),
    (
        Key::ServiceTheDelayNeedsMoreThanItsLimitOnDisk,
        "Задержке нужно {needed}\u{a0}ГБ на диске, это больше предела в {most}\u{a0}ГБ: выберите \
         задержку короче или увеличьте предел на странице «Мгновенная задержка» в настройках.",
    ),
    (
        Key::ServiceTheDelayNeedsMoreThanItsLimitOfMemory,
        "Задержке нужно {needed}\u{a0}МБ памяти, это больше предела в {most}\u{a0}МБ: выберите \
         задержку короче, увеличьте предел или храните её на диске на странице «Мгновенная \
         задержка» в настройках.",
    ),
    (
        Key::ServiceDisplayCaptureIsNotAvailableOn,
        "Захват экрана пока недоступен в этой системе.",
    ),
    (
        Key::ServiceRecordingIsNotAvailableOnThis,
        "Запись пока недоступна в этой системе.",
    ),
    (
        Key::ServiceThisBuildRecordsThePcCanvas,
        "Эта сборка записывает только холст ПК.",
    ),
    (
        Key::ServiceThisBuildRecordsEveryAudioTrack,
        "Эта сборка записывает все звуковые дорожки; выберите «Все дорожки» на странице «Запись».",
    ),
    (
        Key::ServiceThisEncoderRecordsThePcCanvas,
        "Этот кодировщик записывает только холст ПК.",
    ),
    (
        Key::ServiceThisEncoderRecordsMp4Only,
        "Этот кодировщик записывает только MP4.",
    ),
    (Key::ServiceThisCannotBeDoneHere, "здесь это невозможно"),
    (
        Key::ServiceNotImplementedOnThisPlatform,
        "пока недоступно в этой системе: {what}",
    ),
    (Key::ServiceStorageFailed, "не удалось сохранить: {error}"),
    (
        Key::ServiceCouldNotReadTheSavedAppearance,
        "Не удалось прочитать сохранённый внешний вид, поэтому используются значения по \
         умолчанию: {error}.",
    ),
    (Key::ServiceOperationCancelled, "операция отменена"),
    (
        Key::ServiceDisplayCaptureNeedsANewerWindows,
        "Для захвата экрана нужна более новая версия Windows.",
    ),
    (
        Key::ServiceARecordingThreadFailed,
        "Внутренний сбой прервал запись.",
    ),
    (
        Key::ServiceTheRecordingHasNotStartedYet,
        "Запись ещё не началась; повторите попытку чуть позже.",
    ),
    (
        Key::ServiceTheRecordingCouldNotResume,
        "Не удалось продолжить запись.",
    ),
    (Key::ServiceNoDisplayToRecord, "Нет экрана для записи."),
    (
        Key::ServiceTheCanvasCouldNotBeMade,
        "Не удалось создать холст.",
    ),
    (
        Key::ServiceTheFolderMayNotBeWritten,
        "Запись в эту папку запрещена.",
    ),
    (Key::ServiceTheDiskIsFull, "Диск заполнен."),
    (
        Key::ServiceTheFileCouldNotBeCreated,
        "Не удалось создать файл.",
    ),
    (
        Key::ServiceTheDisplayCaptureFailed,
        "Захват экрана прервался.",
    ),
    (
        Key::ServiceTheEncoderCouldNotStart,
        "Не удалось запустить кодировщик.",
    ),
    (
        Key::ServiceOneEncoderMoreCouldNotStart,
        "Не удалось запустить кодировщик: закройте другие приложения, которые ведут запись или \
         трансляцию, либо выключите ненужный холст и повторите попытку.",
    ),
    (
        Key::ServiceTheEncoderCouldNotOpen,
        "Не удалось открыть кодировщик.",
    ),
    (
        Key::ServiceTheFileCouldNotBeWritten,
        "Не удалось записать файл.",
    ),
    (
        Key::ServiceTheThreadsCouldNotStart,
        "Не удалось запустить внутренние потоки.",
    ),
    (
        Key::ServiceTheSettingsAreNotValid,
        "Настройки заданы неправильно.",
    ),
    (
        Key::ServiceTheNameHasAnotherFileType,
        "У имени другой тип файла.",
    ),
    (
        Key::ServicePrimaryDisplayAtFps,
        "Основной экран, {size}, {fps}\u{a0}кадр/с, {codec} ({encoder}).",
    ),
    (
        Key::ServiceTheActiveSceneAtFps,
        "Активная сцена, {size}, {fps}\u{a0}кадр/с, {codec} ({encoder}).",
    ),
    (Key::ServiceSoftware, "программный"),
    (
        Key::ServiceCannotHoldSound,
        "{container} не может содержать звук {codec}.",
    ),
    (
        Key::ServiceCannotHoldVideo,
        "{container} не может содержать видео {codec}.",
    ),
    (
        Key::ServiceTheRecordingCouldNotStart,
        "Не удалось начать запись.",
    ),
    (
        Key::ServicePauseIsNotAvailableWhileLive,
        "Во время трансляции пауза недоступна.",
    ),
    (
        Key::ServiceTheSceneShowsNothingTheRecording,
        "Сцена ничего не показывает: запись чёрная.",
    ),
    (
        Key::ServiceNoSourceOfTheSceneIs,
        "Ни один источник сцены пока не нарисован: запись чёрная.",
    ),
    (
        Key::ServiceTheVendorsEncoderGaveWayToMicrosofts,
        "Кодировщик видеокарты {vendor} не открылся: вместо него используется программный \
         кодировщик H.264.",
    ),
    (
        Key::ServiceTheVendorsEncoderGaveWayToAv1,
        "Кодировщик видеокарты {vendor} не открылся: вместо него используется программный \
         кодировщик AV1.",
    ),
    (
        Key::ServiceTheChosenCardIsNotThere,
        "Видеокарты, выбранной в настройках, нет: используется автоматический выбор.",
    ),
    (
        Key::ServiceTheCardsEncoderGaveWayToMicrosofts,
        "Кодировщик видеокарты не открылся: вместо него используется программный кодировщик H.264.",
    ),
    (
        Key::ServiceTheCardsEncoderGaveWayToAv1,
        "Кодировщик видеокарты не открылся: вместо него используется программный кодировщик AV1.",
    ),
    (
        Key::ServiceMicrosoftsEncoderGaveWayToAv1,
        "Программный кодировщик H.264 не открылся: вместо него используется программный \
         кодировщик AV1.",
    ),
    (
        Key::ServiceRecordingOnTheStreamEncoderThe,
        "Запись через кодировщик трансляции: в файл попадают те же пакеты.",
    ),
    (
        Key::ServiceRecordingInVp9OnAnEncoder,
        "Запись в VP9 через отдельный кодировщик.",
    ),
    (
        Key::ServiceVp9HasNoWorkingEncoderOn,
        "На этом компьютере нет рабочего кодировщика VP9: запись идёт в обычном кодеке.",
    ),
    (
        Key::ServiceNoVp9EncoderWorksHere,
        "Здесь не работает ни один кодировщик VP9.",
    ),
    (
        Key::ServiceRecordingInAv1OnAnEncoder,
        "Запись в AV1 через отдельный кодировщик.",
    ),
    (
        Key::ServiceAv1HasNoWorkingEncoderOn,
        "На этом компьютере нет рабочего кодировщика AV1: запись идёт в обычном кодеке.",
    ),
    (
        Key::ServiceNoAv1EncoderWorksHere,
        "Здесь не работает ни один кодировщик AV1.",
    ),
    (
        Key::ServiceNoSceneIsOnAirOn,
        "На этом холсте нет сцены в эфире: сначала добавьте сцену.",
    ),
    (
        Key::ServiceTheEncoderRefusesASetting,
        "Кодировщик отклонил настройку.",
    ),
    (
        Key::Service1SourceOfTheSceneIs,
        "Не нарисован 1 источник сцены.",
    ),
    (
        Key::ServiceSourcesOfTheSceneAreNot,
        "Не {count:нарисован|нарисованы|нарисованы} {count} {count:источник|источника|источников} \
         сцены.",
    ),
    (
        Key::ServiceRecordingWithoutSoundNoAudioOn,
        "Запись без звука: в этой системе нет звука.",
    ),
    (
        Key::ServiceRecordingWithoutSoundAudioDidNot,
        "Запись без звука: звук не запустился.",
    ),
    (
        Key::ServiceRecordingWithoutSoundAudioIsStill,
        "Запись без звука: звук ещё запускается.",
    ),
    (
        Key::ServiceRecordingWithoutSoundAudioHasStopped,
        "Запись без звука: звук остановился.",
    ),
    (
        Key::ServiceRecordingWithoutSoundTheRoutingIs,
        "Запись без звука: маршрутизация настроена неправильно.",
    ),
    (
        Key::ServiceRecordingWithoutSoundTheTracksFailed,
        "Запись без звука: не удалось свести дорожки.",
    ),
    (
        Key::ServiceARecordingIsAlreadyStartingRunning,
        "запись уже запускается, идёт или останавливается",
    ),
    (Key::ServiceNothingIsBeingRecorded, "ничего не записывается"),
    (Key::ServiceTheFileAlreadyExists, "файл уже существует"),
    (
        Key::ServiceThisRecordingCannotBePaused,
        "Эту запись нельзя приостановить.",
    ),
    (
        Key::ServiceTheRecordingEndedWithAnError,
        "Запись прервалась из-за сбоя; файл сохранён.",
    ),
    (
        Key::ServiceNothingWasRecordedStopped,
        "Ничего не записано: остановлено до первого кадра.",
    ),
    (
        Key::ServiceEveryNameIsTakenTryAgain,
        "Все имена заняты; повторите попытку.",
    ),
    (
        Key::ServiceTheCanvasIsNotRecorded,
        "Холст {name} не записывается: {error}",
    ),
    (
        Key::ServiceCouldNotStartRecording,
        "Не удалось начать запись: {error}",
    ),
    (
        Key::ServiceCouldNotStopRecording,
        "Не удалось остановить запись: {reason}",
    ),
    (
        Key::ServiceTheRecordingStoppedBecauseItsFile,
        "Запись остановилась, потому что не удалось записать файл.",
    ),
    (
        Key::ServiceTheRecordingStoppedBecauseItsFileCould,
        "Запись остановилась, потому что не удалось записать файл; записанное сохранено.",
    ),
    (
        Key::ServiceTheRecordingStoppedBecauseItsDisk,
        "Запись остановилась, потому что диск перестал принимать данные, — так трансляция смогла \
         продолжиться; записанное сохранено.",
    ),
    (
        Key::ServiceTheRecordingStoppedBecauseTheCapture,
        "Запись остановилась из-за отказа захвата или кодировщика; записанное сохранено.",
    ),
    (
        Key::ServiceTheRecordingHasNoFrameYet,
        "в записи пока нет ни одного кадра",
    ),
    (
        Key::ServiceTheRecordingIsPausedAlready,
        "запись уже на паузе",
    ),
    (Key::ServiceTheRecordingIsNotPaused, "запись не на паузе"),
    (
        Key::ServiceTheTimeCannotBePlacedOn,
        "это время не совпадает ни с одним кадром",
    ),
    (
        Key::ServiceTheRecordingFolderIsNotKnown,
        "Папка записи неизвестна.",
    ),
    (
        Key::ServiceTheChannelsCouldNotBeRead,
        "Не удалось прочитать каналы.",
    ),
    (
        Key::ServiceTheStreamCouldNotStart,
        "Не удалось начать трансляцию.",
    ),
    (
        Key::ServiceResumeTheRecordingBeforeGoingLive,
        "Продолжите запись, прежде чем выходить в эфир.",
    ),
    (
        Key::ServiceTheChannelCouldNotBeConnected,
        "Не удалось снова подключить канал.",
    ),
    (
        Key::ServiceTheRelaySettingsCouldNotBe,
        "Не удалось прочитать настройки ретранслятора.",
    ),
    (
        Key::ServiceThatChannelIsAlreadyOn,
        "Этот канал уже включён.",
    ),
    (
        Key::ServiceThatChannelIsNotPartOf,
        "Этот канал не участвует в текущей трансляции; он подключится при следующем выходе в эфир.",
    ),
    (
        Key::ServiceTheChannelCouldNotBeStopped,
        "Не удалось остановить канал: завершите трансляцию, чтобы его остановить.",
    ),
    (
        Key::ServiceTheStreamGoesThroughYourRelay,
        "Трансляция идёт через ваш ретранслятор: включайте и выключайте каналы там.",
    ),
    (
        Key::ServiceCouldNotGoLive,
        "Не удалось выйти в эфир: {error}",
    ),
    (
        Key::ServiceAStreamIsAlreadyStartingRunning,
        "трансляция уже запускается, идёт или останавливается",
    ),
    (Key::ServiceNoStreamIsRunning, "трансляция не идёт"),
    (Key::ServiceTurnOnAChannelFirst, "Сначала включите канал."),
    (Key::ServiceAddASceneFirst, "Сначала добавьте сцену."),
    (
        Key::ServiceThatChannelHasNotFailed,
        "У этого канала нет сбоя.",
    ),
    (
        Key::ServiceThisStreamCannotStopOrStart,
        "В этой трансляции нельзя остановить или запустить отдельный канал.",
    ),
    (
        Key::ServiceTheStreamStoppedBecauseTheCapture,
        "Трансляция остановилась из-за отказа захвата или кодировщика.",
    ),
    (
        Key::ServiceTheCanvasCannotStream,
        "Холст {name} нельзя транслировать: {reason}.",
    ),
    (
        Key::ServiceItsStreamCouldNotStart,
        "не удалось начать его трансляцию",
    ),
    (
        Key::ServiceTheChosenCanvasNoLongerExists,
        "выбранного холста больше нет",
    ),
    (
        Key::ServiceTheChosenCanvasIsTurnedOff,
        "выбранный холст выключен в разделе «Настройки > Видео»",
    ),
    (
        Key::ServiceThisBuildComposesOneCanvasOnly,
        "эта сборка собирает только один холст",
    ),
    (
        Key::ServiceTheCanvasesCouldNotBeRead,
        "не удалось прочитать холсты",
    ),
    (Key::ServiceTooManyCanvases, "слишком много холстов"),
    (
        Key::ServiceThisEncoderCannotChangeItsBitrate,
        "Этот кодировщик не может менять битрейт во время записи, поэтому не может одновременно \
         вести трансляцию.",
    ),
    (
        Key::ServiceTheEncoderCouldNotChangeIts,
        "Кодировщику не удалось изменить битрейт.",
    ),
    (
        Key::ServiceTheProgramPipelineHasEnded,
        "Обработка «Программы» завершилась.",
    ),
    (
        Key::ServiceTheProgramPipelineEnded,
        "обработка «Программы» завершилась",
    ),
    (Key::ServiceARecordingIsAlreadyRunning, "запись уже идёт"),
    (Key::ServiceAStreamIsAlreadyRunning, "трансляция уже идёт"),
    (
        Key::ServiceARecordingCannotPauseWhileLive,
        "во время трансляции запись нельзя приостановить",
    ),
    (Key::ServiceTheRecordingIsPaused, "запись на паузе"),
    (
        Key::ServiceTheDelayIsFixedWhileThe,
        "Во время трансляции задержку менять нельзя: остановите трансляцию, чтобы её изменить.",
    ),
    (
        Key::ServiceTheStreamStartedWithoutADelay,
        "Трансляция началась без задержки: остановите её, задайте задержку и снова выйдите в эфир.",
    ),
    (
        Key::ServiceEmergencyProtectionHoldsEveryChannelBack,
        "Экстренная защита удерживает все каналы: сначала вернитесь в прямой эфир или задайте \
         задержку для всех.",
    ),
    (
        Key::ServiceYourRelayGivesAllItsChannels,
        "Ваш ретранслятор даёт всем каналам одинаковую задержку: задайте её для всех сразу.",
    ),
    (
        Key::ServiceThisChannelIsFinishingWhatIt,
        "Этот канал досылает накопленное: изменить его задержку уже нельзя.",
    ),
    (
        Key::ServiceThisChannelIsNoLongerIn,
        "Этого канала больше нет в вашем списке.",
    ),
    (
        Key::ServiceTooManyChannelsToGiveEach,
        "Слишком много каналов, чтобы дать каждому свою задержку.",
    ),
    (
        Key::ServiceTheDelaySettingCouldNotBe,
        "Не удалось прочитать или сохранить настройку задержки.",
    ),
    (
        Key::ServiceTheStorageSettingsOfTheDelay,
        "Не удалось прочитать настройки хранения задержки.",
    ),
    (
        Key::ServiceTheStreamEndedBecauseEveryChannel,
        "Трансляция завершилась, потому что отказали все каналы.",
    ),
    (
        Key::ServiceThisStreamIsNotDelayed,
        "У этой трансляции нет задержки.",
    ),
    (
        Key::ServiceTheStreamIsStartingChangeThe,
        "Трансляция запускается: измените задержку, когда она пойдёт.",
    ),
    (
        Key::ServiceThisStreamCannotBeDelayedWhile,
        "Эту трансляцию нельзя задержать на ходу: остановите её, задайте задержку и снова выйдите \
         в эфир.",
    ),
    (
        Key::ServiceTheStreamIsFinishingWhatIt,
        "Трансляция досылает накопленное: изменить задержку уже нельзя.",
    ),
    (
        Key::ServiceTheDelayCouldNotStart,
        "Не удалось включить задержку.",
    ),
    (
        Key::ServiceNoFolderCanHoldTheDelay,
        "Ни одна папка не подходит для задержки: выберите папку на странице «Мгновенная задержка» \
         в настройках.",
    ),
    (
        Key::ServiceTheFolderForTheDelayCould,
        "Не удалось прочитать папку задержки.",
    ),
    (
        Key::ServiceTheDelayNeedsGbOnDisk,
        "Задержке нужно {needed}\u{a0}ГБ на диске, а свободно {available}\u{a0}ГБ: выберите \
         задержку короче или другую папку на странице «Мгновенная задержка» в настройках.",
    ),
    (
        Key::ServiceTheDelayIsTooLongFor,
        "Задержка слишком длинная для своего файла.",
    ),
    (
        Key::ServiceMarksAreForADelayedStream,
        "Отметки нужны для трансляции с задержкой: выйдите в эфир с задержкой, затем отмечайте, \
         что происходит.",
    ),
    (Key::ServiceTheReplayBufferIsOff, "Буфер повтора выключен."),
    (
        Key::ServiceTheReplayBufferHoldsNothingYet,
        "Буфер повтора пока пуст: сначала начните запись или трансляцию либо держите клипы \
         наготове.",
    ),
    (
        Key::ServiceTheReplayBufferKeepsTheCanvas,
        "Буфер повтора хранит только холст {name}: сначала начните запись или трансляцию этого \
         холста.",
    ),
    (
        Key::ServiceTheReplayBufferHoldsNothingTo,
        "В буфере повтора пока нечего сохранять.",
    ),
    (
        Key::ServiceThereIsNotEnoughFreeDisk,
        "На диске недостаточно свободного места для повтора.",
    ),
    (
        Key::ServiceTooManyReplaysHaveTheSame,
        "Слишком много повторов с одинаковым именем.",
    ),
    (
        Key::ServiceTheDiskFilledUpWhileThe,
        "Диск заполнился при сохранении повтора, поэтому он не сохранён: освободите место и \
         сохраните снова.",
    ),
    (
        Key::ServiceTheClipSettingsCouldNotBeRead,
        "Не удалось прочитать настройки клипов.",
    ),
    (
        Key::ServiceTheReplayCouldNotBeWritten,
        "Не удалось записать повтор.",
    ),
    (
        Key::ServiceThereIsNoProgramPictureTo,
        "Пока нет изображения «Программы» для сохранения: оно берётся из предпросмотра холста ПК, \
         поэтому включите его и держите на виду.",
    ),
    (
        Key::ServiceTheProgramPictureCannotBeSaved,
        "Изображение «Программы» нельзя сохранить.",
    ),
    (
        Key::ServiceThereIsNotEnoughFreeDiskSpace,
        "На диске недостаточно свободного места для снимка экрана.",
    ),
    (
        Key::ServiceTheFrameCannotBeSavedAs,
        "Этот кадр нельзя сохранить как изображение.",
    ),
    (
        Key::ServiceTooManyScreenshotsHaveTheSame,
        "Слишком много снимков экрана с одинаковым именем.",
    ),
    (
        Key::ServiceTheImageCouldNotBeWritten,
        "Не удалось записать изображение.",
    ),
    (
        Key::ServiceTheFolderOrItsDriveIs,
        "Папка или её диск недоступны.",
    ),
    (Key::ServiceTheFolderIsNotAvailable, "Папка недоступна."),
    (
        Key::ServiceNoPermissionForTheFolder,
        "Нет прав на доступ к папке.",
    ),
    (
        Key::ServiceWindowsProtectsThisFolder,
        "Windows защищает эту папку.",
    ),
    (
        Key::ServiceFreeSpaceCouldNotBeRead,
        "Не удалось узнать свободное место.",
    ),
    (
        Key::ServiceTheRecordingsCouldNotBeListed,
        "Не удалось получить список записей: {reason}.",
    ),
    (
        Key::ServiceThisRecordingIsStillBeingWritten,
        "Эта запись ещё сохраняется.",
    ),
    (
        Key::ServiceThisRecordingCannotBeConvertedTo,
        "Эту запись нельзя преобразовать в такой формат.",
    ),
    (
        Key::ServiceThisRecordingFormatCannotBeConverted,
        "Формат этой записи нельзя преобразовать.",
    ),
    (
        Key::ServiceTheRecordingIsNotCompleteRepair,
        "Запись неполная; сначала восстановите её.",
    ),
    (
        Key::ServiceTheRecordingHasAGapAnd,
        "В записи есть пропуск, её нельзя преобразовать.",
    ),
    (
        Key::ServiceTheRecordingCouldNotBeRead,
        "Не удалось прочитать запись.",
    ),
    (
        Key::ServiceTooManyConvertedCopiesHaveThe,
        "Слишком много преобразованных копий с одинаковым именем.",
    ),
    (
        Key::ServiceTheConversionWasCancelled,
        "Преобразование отменено.",
    ),
    (
        Key::ServiceTheRecordingChangedTryAgain,
        "Запись изменилась; повторите попытку.",
    ),
    (
        Key::ServiceTheConvertedFileCouldNotBe,
        "Не удалось записать преобразованный файл.",
    ),
    (
        Key::ServiceEditOtherSettings,
        "Это видео закодировано с настройками, которые отличаются от нынешних.",
    ),
    (
        Key::ServiceEditNotHere,
        "В этой системе кадры пока нельзя перекодировать.",
    ),
    (
        Key::ServiceEditNoEncoder,
        "Кодировщику не удалось перекодировать кадры.",
    ),
    (
        Key::ServiceEditHdr,
        "Видео HDR можно обрезать только по ключевому кадру.",
    ),
    (Key::ServiceEditAlreadyTall, "Это видео уже вертикальное."),
    (
        Key::ServiceEditOtherPictures,
        "Не удалось прочитать кадры этого видео по одному.",
    ),
    (
        Key::ServiceThereIsNotEnoughFreeDiskSpaceTo,
        "На диске недостаточно свободного места, чтобы преобразовать запись.",
    ),
    (
        Key::ServiceFreeSpaceFellUnderTheStop,
        "Свободного места стало меньше порога остановки, поэтому преобразование остановлено, а \
         незаконченная копия удалена; запись не изменилась.",
    ),
    (
        Key::ServiceThereIsNotEnoughFreeDiskSpaceToExport,
        "На диске недостаточно свободного места, чтобы экспортировать дорожки.",
    ),
    (
        Key::ServiceFreeSpaceFellUnderTheStopLevel,
        "Свободного места стало меньше порога остановки, поэтому экспорт остановлен, а \
         незаконченные файлы удалены; запись не изменилась.",
    ),
    (
        Key::ServiceOpenRecordCannotDecodeTracksYet,
        "Open Record пока не умеет декодировать дорожки {codec}.",
    ),
    (
        Key::ServiceThisTrackCannotBeDecoded,
        "Эту дорожку {codec} нельзя декодировать: {what}.",
    ),
    (
        Key::ServiceThisRecordingFormatCannotBeRead,
        "Формат этой записи не читается для экспорта.",
    ),
    (
        Key::ServiceTheRecordingHasNoAudioTrack,
        "В записи нет звуковой дорожки.",
    ),
    (
        Key::ServiceNoAudioTrackCanBeExported,
        "Ни одну звуковую дорожку нельзя экспортировать: {reason}",
    ),
    (
        Key::ServiceTooManyStemFoldersHaveThe,
        "Слишком много папок с дорожками с одинаковым именем.",
    ),
    (Key::ServiceTheExportWasCancelled, "Экспорт отменён."),
    (
        Key::ServiceATrackCouldNotBeDecoded,
        "Не удалось декодировать одну из дорожек.",
    ),
    (
        Key::ServiceTheStemsCouldNotBeWritten,
        "Не удалось записать экспортированные дорожки.",
    ),
    (
        Key::ServiceMovingFilesToTheTrashIs,
        "Перемещение файлов в корзину пока недоступно в {system}.",
    ),
    (
        Key::ServiceTheFileIsNoLongerThere,
        "Файла больше нет на месте.",
    ),
    (Key::ServiceTheFileWasKept, "Файл оставлен."),
    (
        Key::ServiceThisDriveHasNoRecycleBin,
        "На этом диске нет корзины, поэтому Open Record не удалит файл. Если он больше не нужен, \
         удалите его сами.",
    ),
    (
        Key::ServiceTheRecycleBinOfThisDrive,
        "Корзина этого диска удаляет файлы сразу, поэтому Open Record не удалит файл. Если он \
         больше не нужен, удалите его сами.",
    ),
    (
        Key::ServiceTheFileIsLargerThanThe,
        "Файл больше, чем вмещает корзина этого диска, поэтому Open Record его не удалит. Если он \
         больше не нужен, удалите его сами.",
    ),
    (
        Key::ServiceThisFileCannotGoToThe,
        "Этот файл нельзя отправить в корзину, поэтому Open Record его не удалит. Если он больше \
         не нужен, удалите его сами.",
    ),
    (
        Key::ServiceTheSystemRemovedTheFileFor,
        "Система удалила файл окончательно, а не переместила его в корзину.",
    ),
    (
        Key::ServiceTheSystemDidNotMoveThe,
        "Система не переместила файл. Возможно, он открыт в другом приложении.",
    ),
    (
        Key::ServiceAnotherRecoveryStepIsStillRunning,
        "другое действие восстановления ещё выполняется",
    ),
    (
        Key::ServiceTheRecordingFileIsMissing,
        "файл записи отсутствует",
    ),
    (
        Key::ServiceTheRecordingFileCouldNotBe,
        "не удалось прочитать файл записи",
    ),
    (Key::ServiceTheFileIsEmpty, "файл пуст"),
    (
        Key::ServiceTheFileEndsBeforeItsHeader,
        "файл обрывается раньше, чем полностью записан его заголовок",
    ),
    (
        Key::ServiceTheFileHeaderIsDamaged,
        "заголовок файла повреждён",
    ),
    (
        Key::ServiceTheFileIsNotAFragmented,
        "файл не является фрагментированной записью",
    ),
    (
        Key::ServiceTheFileIsAClassicMp4,
        "это обычный MP4 или MOV, индекс которого записывается только при завершении, а он так и \
         не был записан",
    ),
    (
        Key::ServiceNoFragmentWasCompletelyWritten,
        "ни один фрагмент не записан полностью",
    ),
    (
        Key::ServiceTheRecordingUsesAFormatRecovery,
        "запись в формате, который восстановление не поддерживает",
    ),
    (
        Key::ServiceItIsCompleteAndWasStopped,
        "она полная и остановлена нормально",
    ),
    (Key::ServiceItIsNotAnOpenRecord, "это не запись Open Record"),
    (
        Key::ServiceItDoesNotReadAsComplete,
        "она больше не читается как полная",
    ),
    (
        Key::ServiceNotEnoughFreeSpace,
        "недостаточно свободного места",
    ),
    (
        Key::ServiceTheCopyDoesNotMatchThe,
        "копия «{copy}» не совпадает с записью",
    ),
    (
        Key::ServiceTheCopyCouldNotBeChecked,
        "не удалось проверить копию «{copy}»: {error}",
    ),
    (
        Key::ServiceTheCopyWasNotChecked,
        "копия «{copy}» не проверена",
    ),
    (
        Key::ServiceTheFolderCouldNotBeRead,
        "не удалось прочитать папку «{folder}» ({error})",
    ),
    (
        Key::ServiceTheFolderCouldNotBeReadNamed,
        "не удалось прочитать папку",
    ),
    (Key::ServicePermissionDenied, "доступ запрещён"),
    (
        Key::ServiceThisRecordingIsNoLongerListed,
        "этой записи больше нет в списке; проверьте список снова",
    ),
    (
        Key::ServiceThisRecordingCannotBeRepaired,
        "эту запись нельзя восстановить",
    ),
    (
        Key::ServiceThisRecordingWasAlreadyRepaired,
        "эта запись уже восстановлена",
    ),
    (
        Key::ServiceTheOriginalCanOnlyBeRemoved,
        "оригинал можно удалить только после проверенного восстановления",
    ),
    (
        Key::ServiceTheQuestionNoLongerMatchesThe,
        "вопрос больше не соответствует копии; подтвердите снова",
    ),
    (Key::ServiceItIsBeingRecorded, "она сейчас записывается"),
    (
        Key::ServiceOnlyACompleteRecordingCanBe,
        "оставить как есть можно только полную запись",
    ),
    (
        Key::ServiceThisRecordingWasAlreadyKeptAs,
        "эта запись уже оставлена как есть",
    ),
    (
        Key::ServiceOnlyARecordingNothingCanBe,
        "отклонить можно только запись, из которой ничего нельзя восстановить",
    ),
    (
        Key::ServiceNoShorterPartOfItIs,
        "ни одна более короткая часть не подтверждена как сохранённая на диск",
    ),
    (Key::ServiceCanBeKept, "Можно сохранить: {content}."),
    (
        Key::ServiceConfirmedAsSavedToDisk,
        "Подтверждено как сохранённое на диск: {duration}.",
    ),
    (
        Key::ServiceRepairedCopiesMadeEarlier,
        "Созданные ранее восстановленные копии: {names}.",
    ),
    (
        Key::ServiceInFragments,
        "{duration}, {count} {count:фрагмент|фрагмента|фрагментов}, {size}",
    ),
    (Key::ServiceIn1Fragment, "{duration}, 1 фрагмент, {size}"),
    (Key::ServiceBytes, "{count} {count:байт|байта|байт}"),
    (Key::ServiceKb, "{count}\u{a0}КБ"),
    (Key::ServiceMb, "{count}\u{a0}МБ"),
    (Key::ServiceGb, "{count}\u{a0}ГБ"),
    (Key::ServiceTb, "{count}\u{a0}ТБ"),
    (
        Key::ServiceLostAtLeastFramesStillBeing,
        "Потеряно: не меньше {duration}. Кадры, которые ещё кодировались в момент сбоя, не попали \
         в файл.",
    ),
    (
        Key::ServiceLostAtLeastInTheLast,
        "Потеряно: не меньше {duration}, в последних {size} файла. Кадры, которые ещё \
         кодировались в момент сбоя, не попали в файл.",
    ),
    (
        Key::ServiceLostTheLastOfTheFile,
        "Потеряно: последние {size} файла; сколько они длились, неизвестно. Кадры, которые ещё \
         кодировались в момент сбоя, не попали в файл.",
    ),
    (
        Key::ServiceTheLastWereWrittenButNot,
        "Последние {duration} записаны, но не подтверждены как сохранённые на диск; они могут \
         быть повреждены, если у компьютера пропало питание.",
    ),
    (
        Key::ServiceTheFileLastsButItsJournal,
        "Файл длится {found}, а в его журнале отмечено {expected}.",
    ),
    (
        Key::ServiceAnEarlierRepairWasInterruptedAnd,
        "Прошлое восстановление было прервано и оставило 1 незаконченный файл; следующее \
         восстановление его удалит.",
    ),
    (
        Key::ServiceAnEarlierRepairWasInterruptedAndLeft,
        "Прошлое восстановление было прервано и оставило {count} {count:незаконченный \
         файл|незаконченных файла|незаконченных файлов}; следующее восстановление их удалит.",
    ),
    (
        Key::ServiceTheFileCouldNotBeRead,
        "Не удалось прочитать файл ({cause}).",
    ),
    (
        Key::ServiceTheRecoveryJournalIsDamagedAnd,
        "Журнал восстановления повреждён и не использован; файл проверен сам по себе.",
    ),
    (
        Key::ServiceTheRecoveryJournalCouldNotBe,
        "Журнал восстановления не удалось прочитать, он не использован; файл проверен сам по себе.",
    ),
    (
        Key::ServicePartOfTheRecoveryJournalIs,
        "Часть журнала восстановления повреждена; использованы только записи до повреждения.",
    ),
    (
        Key::ServiceTheRecoveryJournalNamesADifferent,
        "В журнале восстановления указан другой файл, он не использован; файл проверен сам по \
         себе.",
    ),
    (
        Key::ServiceTheRecoveryJournalSaysMoreWas,
        "По журналу восстановления на диск сохранено больше, чем сейчас есть в файле; возможно, \
         диск потерял данные.",
    ),
    (
        Key::ServiceTheRecoveryJournalDoesNotMatch,
        "Журнал восстановления не соответствует файлу; файл проверен сам по себе.",
    ),
    (
        Key::ServiceTheRecordingWasStoppedCleanlyBut,
        "Запись остановлена нормально, но файл больше не соответствует записанному; возможно, с \
         тех пор его обрезали или изменили.",
    ),
    (
        Key::ServiceThisFileChangedAFewSeconds,
        "Этот файл изменился несколько секунд назад, возможно, запись ещё идёт.",
    ),
    (
        Key::ServiceItWasDismissedEarlierButIt,
        "Раньше она была отклонена, но с тех пор изменилась или теперь её можно восстановить, \
         поэтому она снова в списке.",
    ),
    (
        Key::ServiceANoteThatItWasDismissed,
        "Не удалось прочитать отметку о прежнем отклонении, поэтому запись снова в списке.",
    ),
    (
        Key::ServiceTheFileEndsInTheMiddle,
        "Файл обрывается посреди фрагмента: последние {size} неполные.",
    ),
    (
        Key::ServiceTheFragmentIndexAtTheEnd,
        "Индекс фрагментов в конце файла повреждён; его {size} не используются. Все фрагменты до \
         него целые.",
    ),
    (
        Key::ServiceThisRecordingShowsTheDisplay,
        "Эта запись показывает экран, а не сцену: остановите её и начните снова.",
    ),
    (
        Key::ServiceRecoveryNotRepairable,
        "«{name}» нельзя восстановить или проверить: {reason}",
    ),
    (
        Key::ServiceRecoveryNothingConfirmed,
        "в «{name}» ничего не подтверждено как сохранённое на диск; восстановите вместо этого все \
         целые фрагменты",
    ),
    (
        Key::ServiceRecoveryChangedSinceScan,
        "«{name}» изменился после проверки; проверьте папку снова",
    ),
    (
        Key::ServiceRecoveryNoSpace,
        "недостаточно свободного места: копии нужно {size} с запасом, свободно {free}",
    ),
    (
        Key::ServiceRecoveryFreeSpaceUnknown,
        "не удалось узнать свободное место в папке «{name}» ({reason})",
    ),
    (
        Key::ServiceRecoveryNoCopyName,
        "все имена для восстановленной копии «{name}» уже заняты",
    ),
    (Key::ServiceRecoveryCancelled, "операция отменена"),
    (
        Key::ServiceRecoveryNotACopy,
        "«{name}» не является восстановленной копией этой записи",
    ),
    (
        Key::ServiceRecoveryCopyRemoved,
        "копия «{name}» не прошла проверку после записи и удалена",
    ),
    (
        Key::ServiceRecoveryNotValidated,
        "«{name}» в этом сеансе не прошёл проверку; сначала проверьте его",
    ),
    (
        Key::ServiceRecoveryChangedSinceCheck,
        "«{name}» изменился после проверки; проверьте его снова",
    ),
    (
        Key::ServiceRecoveryMayStillRecord,
        "«{name}» изменился несколько секунд назад, возможно, запись ещё идёт; ничего не удалено",
    ),
    (
        Key::ServiceRecoveryNotDismissable,
        "«{name}» нельзя отклонить: {reason}",
    ),
    (
        Key::ServiceRecoveryDismissUnsupported,
        "здесь нельзя отклонять записи",
    ),
    (
        Key::ServiceRecoveryFileFailed,
        "«{name}» не удалось прочитать, записать или удалить ({reason})",
    ),
    (
        Key::ServiceRecoveryFileHeld,
        "«{name}» открыт в другом приложении; закройте его там и повторите попытку",
    ),
    (
        Key::ServiceRecoveryFileGone,
        "«{name}» больше нет на месте; проверьте папку снова",
    ),
    (
        Key::ServiceRecoveryNoRoomFor,
        "на диске не осталось места для «{name}»; освободите место и повторите попытку",
    ),
    (
        Key::ServiceRecoveryAnotherProgram,
        "Этот файл открыт в другом приложении.",
    ),
    (
        Key::ServiceRecoveryFolderGone,
        "выбранная вами папка записей не найдена; подключите её диск и проверьте снова",
    ),
    (
        Key::ServiceRecoveryIsWhole,
        "она полная, но остановлена некорректно",
    ),
    (Key::ServiceRecoveryIsPart, "часть можно восстановить"),
    (
        Key::ServiceRecoveryIsLost,
        "ничего нельзя восстановить: {reason}",
    ),
    (
        Key::ServiceRecoveryIsNewer,
        "она записана более новой версией Open Record (версия журнала {version})",
    ),
    (
        Key::ServiceRecoveryDamaged,
        "Фрагмент {fragment} повреждён ({reason}); он и всё после него, {size}, не подлежит \
         использованию.",
    ),
    (
        Key::ServiceRecoveryBlank,
        "Там, где должен начинаться следующий фрагмент, в файле пустота; последние {size} не \
         подлежат использованию.",
    ),
    (
        Key::ServiceRecoveryTrackSkips,
        "Дорожка {track} пропускает {duration} на фрагменте {fragment}.",
    ),
    (
        Key::ServiceRecoveryTrackGoesBack,
        "Дорожка {track} возвращается назад на {duration} на фрагменте {fragment}.",
    ),
    (
        Key::ServiceRecoveryMoreJumps,
        "На шкале времени ещё {count} {count:скачок|скачка|скачков}.",
    ),
    (Key::ServiceRecoveryBoxSize, "у блока невозможный размер"),
    (
        Key::ServiceRecoveryUnexpectedBox,
        "в нём есть блок, которого там быть не должно",
    ),
    (
        Key::ServiceRecoveryHeaderTooLarge,
        "его заголовок намного больше, чем бывает у любой записи",
    ),
    (
        Key::ServiceRecoveryOutOfSequence,
        "его номер не следует за предыдущим фрагментом",
    ),
    (
        Key::ServiceRecoveryUnknownTrack,
        "в нём указана дорожка, которой нет в файле",
    ),
    (
        Key::ServiceRecoveryMalformedHeader,
        "его заголовок составлен неправильно",
    ),
    (
        Key::ServiceRecoveryDataLayout,
        "его данные не соответствуют заголовку",
    ),
    (
        Key::ServiceRecoveryChecksum,
        "его содержимое не совпадает с контрольной суммой из журнала",
    ),
    (
        Key::ServiceTheGraphicsDeviceWasResetThe,
        "Видеокарта была перезапущена; захват открывается снова.",
    ),
    (
        Key::ServiceThePreviewCouldNotStart,
        "Не удалось запустить предпросмотр.",
    ),
    (
        Key::ServiceThePreviewCouldNotBeDrawn,
        "Не удалось нарисовать предпросмотр.",
    ),
    (
        Key::ServiceTheSceneCouldNotBeLaid,
        "Не удалось расположить сцену.",
    ),
    (
        Key::ServiceTheTransitionCouldNotBeDrawn,
        "Не удалось нарисовать переход.",
    ),
    (
        Key::ServiceTheFiltersCouldNotBeDrawn,
        "Не удалось нарисовать фильтры.",
    ),
    (
        Key::ServiceTheMaskImageCouldNotBe,
        "Не удалось прочитать изображение маски.",
    ),
    (
        Key::ServiceThisSourceHasNotSentA,
        "Этот источник ещё не прислал изображение.",
    ),
    (
        Key::ServiceChooseACameraOrCaptureCard,
        "Выберите камеру или карту захвата.",
    ),
    (Key::ServiceChooseAnImageFile, "Выберите файл изображения."),
    (Key::ServiceChooseADisplay, "Выберите экран."),
    (Key::ServiceChooseAWindow, "Выберите окно."),
    (Key::ServiceTextIsNotDrawnYet, "Текст пока не рисуется."),
    (
        Key::ServiceTheChatWidgetIsNotDrawn,
        "Виджет чата пока не рисуется на холсте.",
    ),
    (
        Key::ServiceTheAlertWidgetIsNotDrawn,
        "Виджет оповещений пока не рисуется на холсте.",
    ),
    (
        Key::ServiceTheSourceStoppedBeforeItWas,
        "Источник остановился, не успев подготовиться.",
    ),
    (
        Key::ServiceTheCaptureDeliveredFramesThePreview,
        "Захват прислал кадры, которые предпросмотр не может нарисовать.",
    ),
    (
        Key::ServiceTheSourceCouldNotBeOpened,
        "Не удалось открыть источник.",
    ),
    (
        Key::ServiceTheDisplaysCouldNotBeListed,
        "Не удалось получить список экранов.",
    ),
    (
        Key::ServiceThisDisplayIsNotConnected,
        "Этот экран не подключён.",
    ),
    (
        Key::ServiceTheDisplayCouldNotBeCaptured,
        "Не удалось захватить экран.",
    ),
    (Key::ServicePortalChooseAScreen, "Выбрать экран…"),
    (Key::ServicePortalChooseAWindow, "Выбрать окно…"),
    (Key::ServiceChosenScreen, "Выбранный экран {count}"),
    (Key::ServiceChosenWindow, "Выбранное окно {count}"),
    (
        Key::ServiceNoDesktopSession,
        "Экран нельзя захватить: Open Record работает не в сеансе рабочего стола.",
    ),
    (
        Key::ServiceNoCapturePortal,
        "Экран нельзя захватить: у этого рабочего стола Wayland нет портала захвата экрана. \
         Установите xdg-desktop-portal и портал для этого рабочего стола.",
    ),
    (
        Key::ServiceNoPipeWire,
        "Экран нельзя захватить: PipeWire не установлен.",
    ),
    (
        Key::ServiceNoXServer,
        "Экран нельзя захватить: сервер X не отвечает.",
    ),
    (
        Key::ServiceXDesktopColours,
        "Экран нельзя захватить: этот рабочий стол X11 не использует 24-битный цвет.",
    ),
    (
        Key::ServiceMacosKeepsFromRecordingTheScreen,
        "Open Record пока не может записывать экран. Разрешите это в «Системные настройки», \
         «Конфиденциальность и безопасность», затем откройте приложение снова.",
    ),
    (
        Key::ServiceTheSystemDoesNotAllowDisplays,
        "Система не разрешает захватывать экраны.",
    ),
    (
        Key::ServiceTheDisplayIsNoLongerAvailable,
        "Этот экран больше недоступен.",
    ),
    (
        Key::ServiceTheWindowsCouldNotBeListed,
        "Не удалось получить список окон.",
    ),
    (Key::ServiceThisWindowIsNotOpen, "Это окно не открыто."),
    (
        Key::ServiceTheWindowCouldNotBeCaptured,
        "Не удалось захватить окно.",
    ),
    (
        Key::ServiceTheSystemDoesNotAllowWindows,
        "Система не разрешает захватывать окна.",
    ),
    (
        Key::ServiceThisVersionOfWindowsDoesNot,
        "Эта система не разрешает захватывать это окно.",
    ),
    (Key::ServiceTheWindowWasClosed, "Окно закрыто."),
    (
        Key::ServiceThisBuildCannotCapturePartOf,
        "Эта сборка не может захватывать часть экрана.",
    ),
    (
        Key::ServiceTheChosenPartDoesNotFit,
        "Выбранная область не помещается на экране.",
    ),
    (
        Key::ServiceWaitingForTheFirstFrame,
        "Ожидание первого кадра.",
    ),
    (
        Key::ServiceSkewedItemsAreNotDrawnYet,
        "Наклонённые элементы пока не рисуются.",
    ),
    (
        Key::ServiceItemsCutByANestedScene,
        "Элементы, обрезанные краями вложенной сцены, пока не рисуются.",
    ),
    (
        Key::ServiceThePictureOfTheDisplayCould,
        "Не удалось показать изображение экрана.",
    ),
    (
        Key::ServiceTheDisplaysCouldNotBePlaced,
        "Не удалось расположить экраны.",
    ),
    (
        Key::ServiceNoPictureOfTheDisplayCould,
        "Не удалось получить изображение экрана.",
    ),
    (Key::ServiceTheDisplayIsNotConnected, "Экран не подключён."),
    (
        Key::ServiceScreenCaptureIsNotAllowedFor,
        "Open Record не разрешён захват экрана.",
    ),
    (
        Key::ServiceTheSlideshowFolderCouldNotBe,
        "Не удалось открыть папку слайд-шоу.",
    ),
    (
        Key::ServiceChooseTheSlideshowFolderNotA,
        "Выберите папку слайд-шоу, а не файл.",
    ),
    (
        Key::ServiceTheSlideshowFolderCouldNotBeRead,
        "Не удалось прочитать папку слайд-шоу.",
    ),
    (
        Key::ServiceTheSlideshowFolderHoldsNoPng,
        "В папке слайд-шоу нет изображений PNG, JPEG, BMP, GIF или WebP.",
    ),
    (
        Key::ServiceTheSlideshowFolderHoldsImagesAt,
        "В папке слайд-шоу {count} {count:изображение|изображения|изображений}; показывается не \
         больше {most}.",
    ),
    (
        Key::ServiceTheImageIsTooLargeAt,
        "Изображение слишком большое: не больше {side} пикселей по стороне и {area} мегапикселей.",
    ),
    (
        Key::ServiceTheImageFileCouldNotBe,
        "Не удалось открыть файл изображения.",
    ),
    (
        Key::ServiceChooseAFileNotAFolder,
        "Выберите файл, а не папку.",
    ),
    (
        Key::ServiceTheImageFileIsLargerThan,
        "Файл изображения больше {size}\u{a0}МиБ.",
    ),
    (
        Key::ServiceChooseAPngJpegBmpGif,
        "Выберите изображение PNG, JPEG, BMP, GIF или WebP.",
    ),
    (
        Key::ServiceTheImageIsTooLarge,
        "Изображение слишком большое.",
    ),
    (
        Key::ServiceTheImageFileCouldNotBeRead,
        "Не удалось прочитать файл изображения.",
    ),
    (
        Key::ServiceTheImageFileIsDamagedOr,
        "Файл изображения повреждён или это не изображение.",
    ),
    (Key::ServiceTheVideoFileIsMissing, "Видеофайл отсутствует."),
    (Key::ServiceThisIsAFolderNotA, "Это папка, а не видеофайл."),
    (
        Key::ServiceTheVideoCouldNotBeOpened,
        "Не удалось открыть видео.",
    ),
    (
        Key::ServiceMediaFoundationIsNotAvailableOn,
        "Media Foundation недоступна в этой системе.",
    ),
    (
        Key::ServiceTheVideoFileCannotBeRead,
        "Видеофайл нельзя прочитать: доступ запрещён.",
    ),
    (
        Key::ServiceTheVideoFileIsInUse,
        "Видеофайл занят другим приложением.",
    ),
    (
        Key::ServiceWindowsCannotReadThisKindOf,
        "Эта система не может читать файлы такого типа.",
    ),
    (
        Key::ServiceThisComputerCannotReadThisKindOf,
        "Этот компьютер не может читать файлы такого типа.",
    ),
    (
        Key::ServiceTheVideoFileCouldNotBe,
        "Не удалось открыть видеофайл.",
    ),
    (
        Key::ServiceWindowsHasNoDecoderForThis,
        "В этой системе нет декодера для формата этого видео ({name}).",
    ),
    (
        Key::ServiceThisComputerHasNoDecoderForThis,
        "На этом компьютере нет декодера для формата этого видео ({name}).",
    ),
    (
        Key::ServiceWindowsHasNoDecoderForThisVideo,
        "В этой системе нет декодера для формата этого видео.",
    ),
    (
        Key::ServiceThisComputerHasNoDecoderForThisVideo,
        "На этом компьютере нет декодера для формата этого видео.",
    ),
    (Key::ServiceThisFileHasNoVideo, "В этом файле нет видео."),
    (
        Key::ServiceTheVideoFileCouldNotBeRead,
        "Не удалось прочитать видеофайл.",
    ),
    (
        Key::ServiceTheVideoFileCannotBeReadFrom,
        "Видеофайл нельзя прочитать из этого места.",
    ),
    (
        Key::ServiceAPictureOfTheVideoCould,
        "Не удалось прочитать один из кадров видео.",
    ),
    (
        Key::ServiceThatDisplayIsNotConnected,
        "Этот экран не подключён.",
    ),
    (
        Key::ServiceThatCanvasNoLongerExists,
        "Этого холста больше нет.",
    ),
    (Key::ServiceThatCanvasIsTurnedOff, "Этот холст выключен."),
    (
        Key::ServiceThatSceneNoLongerExists,
        "Этой сцены больше нет.",
    ),
    (Key::ServiceStudioModeIsOff, "режим студии выключен"),
    (
        Key::ServiceInStudioModeTheProgramChanges,
        "в режиме студии «Программа» меняется только через переход",
    ),
    (Key::ServiceSceneDoesNotExist, "сцены {id} не существует"),
    (
        Key::ServiceTheRequestedSizeIsEmpty,
        "Запрошен пустой размер.",
    ),
    (
        Key::ServiceTheRequestedFrameRateIsNot,
        "Запрошена недопустимая частота кадров.",
    ),
    (
        Key::ServiceTheDeviceListsNoVideoModes,
        "Устройство не сообщает ни одного видеорежима.",
    ),
    (
        Key::ServiceTheDeviceOnlyOffersFormatsOpen,
        "Устройство предлагает только форматы, которые Open Record не умеет читать.",
    ),
    (
        Key::ServiceTheDeviceDoesNotOfferThe,
        "Устройство не поддерживает формат {format}.",
    ),
    (
        Key::ServiceTheDeviceDoesNotOffer,
        "Устройство не поддерживает {size}.",
    ),
    (
        Key::ServiceTheDeviceOffersNoModeAt,
        "У устройства нет подходящего режима с частотой {rate}\u{a0}кадр/с.",
    ),
    (Key::ServiceEnterAName, "Введите имя."),
    (Key::ServiceUseAtMost64Characters, "Не больше 64 символов."),
    (
        Key::ServiceRemoveControlCharacters,
        "Уберите управляющие символы.",
    ),
    (
        Key::ServiceWindowsDidNotGetPermissionSo,
        "Windows не получила разрешения, поэтому ничего не изменилось.",
    ),
    (
        Key::ServiceThisBuildOfOpenRecordHas,
        "В этой сборке Open Record нет компонента камеры.",
    ),
    (
        Key::ServiceAnAppIsUsingTheCamera,
        "Камеру использует другое приложение. Закройте такие приложения и повторите попытку.",
    ),
    (
        Key::ServiceCouldNotSaveTheName,
        "Не удалось сохранить имя: {error}",
    ),
    (Key::ServiceVirtualCamera, "виртуальная камера: {reason}"),
    (
        Key::ServiceVirtualCameraFeed,
        "изображение виртуальной камеры: {reason}",
    ),
    (
        Key::ServiceTheProgramStoppedSendingPicturesTo,
        "«Программа» перестала отправлять изображение в камеру.",
    ),
    (
        Key::ServiceTheCameraAskedForAPicture,
        "Камера запросила изображение без размера или частоты.",
    ),
    (
        Key::ServiceTheProgramHasNoPictureFor,
        "В «Программе» нет изображения для камеры.",
    ),
    (
        Key::ServiceCannotStoreTheAudioRouting,
        "не удалось сохранить маршрутизацию звука: {error}",
    ),
    (
        Key::ServiceTheAudioEngineRefusedTheRouting,
        "звуковой движок отклонил маршрутизацию: {error}",
    ),
    (Key::ServiceDoesNotExist, "{node} не существует"),
    (
        Key::ServiceAtMostPresetsAreAllowed,
        "пресетов может быть не больше {max}",
    ),
    (
        Key::ServiceInvalidPresetName,
        "имя пресета: от 1 до 64 символов, без управляющих символов",
    ),
    (
        Key::ServiceCannotReadThePreset,
        "не удалось прочитать пресет: {error}",
    ),
    (
        Key::ServiceThePresetIsNotAValid,
        "пресет содержит неправильную маршрутизацию ({count} {count:проблема|проблемы|проблем})",
    ),
    (
        Key::ServiceTheEffectPresetHasNoEffect,
        "в пресете эффектов нет эффектов, их слишком много или значение вне допустимых пределов",
    ),
    (
        Key::ServiceAChainHoldsAtMostEffects,
        "в цепочке может быть не больше {max} {max:эффекта|эффектов|эффектов}",
    ),
    (
        Key::ServiceThereIsNoEffectTheChain,
        "эффекта {number} нет (всего в цепочке: {count})",
    ),
    (
        Key::ServiceAtMostNodesMayCarryEffects,
        "эффекты могут быть не больше чем у {max} {max:узла|узлов|узлов}",
    ),
    (
        Key::ServiceCannotBeMonitored,
        "{name} нельзя прослушивать: {reason}",
    ),
    (Key::ServiceThereIsNothingToPaste, "нечего вставлять"),
    (
        Key::ServiceANodeCannotFeedItself,
        "узел не может питать сам себя",
    ),
    (
        Key::ServiceAnInputDoesNotReceiveSignal,
        "вход не принимает сигнал",
    ),
    (
        Key::ServiceAlreadyJoinsTheseNodes,
        "{link} уже соединяет эти узлы; дублируйте её, чтобы брать звук источника в другой точке",
    ),
    (
        Key::ServiceAlreadyReadsThatPoint,
        "{link} уже берёт звук источника в этой точке",
    ),
    (
        Key::ServiceEveryPointIsRead,
        "связи между этими узлами уже берут звук источника во всех точках",
    ),
    (
        Key::ServiceThisLinkWouldMakeAFeedback,
        "эта связь зациклила бы звук",
    ),
    (
        Key::ServiceARecordingTakesTracksOnly,
        "запись принимает только дорожки: сначала направьте этот звук на дорожку",
    ),
    (
        Key::ServiceAChannelTakesATrackOrABus,
        "канал принимает дорожку или шину: сначала направьте этот звук на дорожку",
    ),
    (
        Key::ServiceAChannelCannotCarryAMonitoring,
        "канал не может передавать шину прослушивания или выход на устройство",
    ),
    (
        Key::ServiceAChannelCarriesTwoAudioChannels,
        "канал передаёт не больше двух звуковых каналов",
    ),
    (Key::ServiceTheseTwoAreAlreadyWired, "они уже соединены"),
    (Key::ServiceTheseTwoAreNotWired, "они не соединены"),
    (
        Key::ServiceARecordingKeepsAtLeastOneTrack,
        "в записи остаётся хотя бы одна дорожка",
    ),
    (
        Key::ServiceAChannelAlwaysCarriesOneSound,
        "канал всегда передаёт один звук: подключите к нему другую дорожку, чтобы заменить эту",
    ),
    (
        Key::ServiceAtMostChannelsCarryTheirOwn,
        "свой звук может быть не больше чем у {limit} {limit:канала|каналов|каналов}",
    ),
    (
        Key::ServiceTheGainMustBeFromSilence,
        "усиление должно быть от тишины до +24\u{a0}дБ",
    ),
    (Key::ServiceAlwaysHasAColour, "{node}: цвет есть всегда"),
    (
        Key::ServiceHasNoFaderToMute,
        "{node}: нет фейдера, который можно заглушить",
    ),
    (Key::ServiceNothingIsSelected, "ничего не выбрано"),
    (Key::ServiceIsNotAnAuxBus, "{bus} — не шина Aux"),
    (Key::ServiceIsNotASend, "{link} — не посыл"),
    (
        Key::ServiceAudioDevicesAreNotSupported,
        "звуковые устройства не поддерживаются: {what}",
    ),
    (
        Key::ServiceAudioEndpointNotFound,
        "звуковое устройство не найдено",
    ),
    (
        Key::ServiceSeveralAudioEndpointsShareTheRemembered,
        "сохранённое имя есть у нескольких звуковых устройств",
    ),
    (
        Key::ServiceUnsupportedAudioFormat,
        "формат звука не поддерживается: {format}",
    ),
    (Key::ServiceAudioDeviceLost, "звуковое устройство потеряно"),
    (Key::ServiceAudioEngineStopped, "звуковой движок остановлен"),
    (
        Key::ServiceTheMonitorWouldFeedBack,
        "прослушивание зациклило бы звук: {reason}",
    ),
    (
        Key::ServiceThisDeviceDoesNotReportThe,
        "это устройство не сообщает, какие размеры буфера оно принимает; используется размер по \
         умолчанию",
    ),
    (
        Key::ServiceThisDeviceReportsBufferSizesThat,
        "это устройство сообщает непригодные размеры буфера",
    ),
    (
        Key::ServiceThisInputIsNoLongerIn,
        "этого входа больше нет в маршрутизации звука",
    ),
    (
        Key::ServiceSafeModeTheSavedAudioRouting,
        "Безопасный режим: в этом сеансе сохранённая маршрутизация звука не открывается.",
    ),
    (
        Key::ServiceTheAudioRoutingCouldNotBe,
        "Не удалось загрузить или сохранить маршрутизацию звука: см. журнал.",
    ),
    (
        Key::ServiceTheLowestStreamBitrateMustBe,
        "Минимальный битрейт трансляции должен быть от 25 до 100\u{a0}%.",
    ),
    (
        Key::ServiceTheSignInConfigurationIsInvalid,
        "вход в аккаунт настроен неправильно: {what}",
    ),
    (
        Key::ServiceTheSignInListenerCouldNot,
        "не удалось открыть приём ответа входа на локальном интерфейсе",
    ),
    (Key::ServiceTheSignInTimedOut, "время входа истекло"),
    (Key::ServiceTheSignInWasCancelled, "вход отменён"),
    (
        Key::ServiceTheSignInReplyCouldNot,
        "не удалось проверить ответ на вход",
    ),
    (
        Key::ServiceTheSignInReplyCarriedNo,
        "в ответе на вход нет кода авторизации",
    ),
    (
        Key::ServiceThePlatformRefusedTheSignIn,
        "платформа отклонила вход ({code})",
    ),
    (
        Key::ServiceThePlatformRefusedTheRequest,
        "платформа отклонила запрос ({code})",
    ),
    (
        Key::ServiceThePlatformAnsweredWithHttpStatus,
        "платформа ответила статусом HTTP {status}",
    ),
    (
        Key::ServiceThePlatformAnswerCouldNotBe,
        "не удалось прочитать ответ платформы",
    ),
    (
        Key::ServiceThePlatformCouldNotBeReached,
        "не удалось связаться с платформой",
    ),
    (
        Key::ServiceSigningInToThisPlatformIs,
        "вход на эту платформу сейчас недоступен; повторите попытку позже",
    ),
    (
        Key::ServiceNoAccountIsLinkedToThis,
        "к этой площадке не привязан аккаунт",
    ),
    (
        Key::ServiceTheSignInHasExpiredOr,
        "срок входа истёк или он отозван; войдите снова",
    ),
    (
        Key::ServiceThePlatformGaveNoWayTo,
        "платформа не дала способа продлить этот вход; он действует до истечения срока",
    ),
    (
        Key::ServiceSecureCredentialStorageFailed,
        "системное хранилище учётных данных не ответило",
    ),
    (
        Key::ServiceNoSecretService,
        "защищённое хранилище учётных данных недоступно: в этом сеансе не отвечает ни одна служба \
         Secret Service, например GNOME Keyring или KWallet",
    ),
    (
        Key::ServiceTheSystemRandomSourceFailed,
        "системный источник случайных чисел не ответил",
    ),
    (
        Key::ServiceARecordingIsRunningStopIt,
        "идёт запись. Остановите её, затем обновите приложение",
    ),
    (
        Key::ServiceAStreamIsRunningEndIt,
        "идёт трансляция. Завершите её, затем обновите приложение",
    ),
    (
        Key::ServiceCannotListTheReleasesOnGithub,
        "не удалось получить список версий на GitHub: {reason}",
    ),
    (
        Key::ServiceCannotStartTheInstaller,
        "не удалось запустить установщик: {reason}",
    ),
    (
        Key::ServiceThePackageIsNotSignedBy,
        "Пакет не подписан доверенным ключом.",
    ),
    (
        Key::ServiceThePackageIsDamagedOrWas,
        "Пакет повреждён или изменён.",
    ),
    (
        Key::ServiceThePackageIsNotAValid,
        "Пакет не является плагином Open Record.",
    ),
    (
        Key::ServiceThisPluginNeedsADifferentVersion,
        "Этому плагину нужна другая версия Open Record.",
    ),
    (
        Key::ServiceThisPluginDoesNotRunOn,
        "Этот плагин не работает в этой системе.",
    ),
    (
        Key::ServiceThePluginNeedsPermissionsThatWere,
        "Плагину нужны разрешения, которые не были даны.",
    ),
    (
        Key::ServiceNoSuchPluginIsInstalled,
        "Такой плагин не установлен.",
    ),
    (
        Key::ServicePluginsCouldNotBeReadOr,
        "Не удалось прочитать или записать плагины.",
    ),
    (
        Key::ServiceTooLittleFreeSpaceToRecord,
        "Слишком мало свободного места для записи: освободите место, выберите другую папку или \
         уменьшите порог остановки в настройках.",
    ),
    (
        Key::ServiceDiskSpaceIsLowTheRecording,
        "На диске мало места: запись остановится, прежде чем он заполнится.",
    ),
    (
        Key::ServiceFreeSpaceFellUnderTheStopLevelSo,
        "Свободного места стало меньше порога остановки, поэтому запись остановлена; файл \
         сохранён.",
    ),
    (
        Key::ServiceNoMobileCanvasIsOnTurn,
        "Мобильный холст не включён: включите его в разделе «Настройки > Видео» или записывайте \
         другой холст.",
    ),
    (
        Key::ServiceNoPcCanvasIsOnTurn,
        "Холст ПК не включён: включите его в разделе «Настройки > Видео» или записывайте другой \
         холст.",
    ),
    (
        Key::ServiceDoesNotTakeSoundChooseMp4,
        "{container} не принимает звук {codec}: выберите {formats}, другой кодек в разделе \
         «Настройки > Звук» или отключите дорожки.",
    ),
    (Key::ServiceMp4OrMkv, "MP4 или MKV"),
    (Key::ServiceMp4MkvOrWebm, "MP4, MKV или WebM"),
    (
        Key::ServiceThereIsNotEnoughFreeSpace,
        "Недостаточно свободного места для аварийного резерва.",
    ),
    (
        Key::ServiceTheEmergencyReserveCouldNotBe,
        "Не удалось записать или удалить аварийный резерв.",
    ),
    (
        Key::ServiceChoosingAFolderForTheDelay,
        "Выбор папки для задержки недоступен в этой сборке.",
    ),
    (
        Key::ServiceThisPermissionCannotBeAskedFor,
        "Здесь это разрешение запросить нельзя.",
    ),
    (
        Key::ServiceThePermissionRequestFailed,
        "Не удалось запросить разрешение.",
    ),
    (
        Key::ServiceTooManyAlertsAreWaitingTo,
        "Слишком много оповещений ждут показа.",
    ),
    (
        Key::ServiceThisAlertWidgetIsNotIn,
        "Этого виджета оповещений нет в сценах.",
    ),
    (
        Key::ServiceTheCouldNotBeListed,
        "Не удалось получить список ({what}).",
    ),
    (
        Key::ServiceTheChatWidgetCouldNotBe,
        "Не удалось нарисовать виджет чата.",
    ),
    (
        Key::ServiceThisBuildCannotCaptureCamerasOr,
        "Эта сборка не может захватывать камеры и карты захвата.",
    ),
    (
        Key::ServiceAddVideosToThePlaylist,
        "Добавьте видео в плейлист.",
    ),
    (
        Key::ServiceVideoFilesAreNotPlayedIn,
        "Эта сборка не воспроизводит видеофайлы.",
    ),
    (
        Key::ServiceThePlaylistCouldNotBeOpened,
        "Не удалось открыть плейлист.",
    ),
    (
        Key::ServiceThisVideoHasNoPicture,
        "В этом видео нет изображения.",
    ),
    (
        Key::ServiceThisVideoIsLargerThan3840,
        "Это видео больше 3840 × 2160.",
    ),
    (Key::ServiceConnectingToTheAddress, "Подключение к адресу."),
    (
        Key::ServiceTheAddressCouldNotBeOpened,
        "Не удалось открыть адрес.",
    ),
    (Key::ServiceTheStreamEnded, "Поток завершился."),
    (
        Key::ServiceTypeTheAddressOfTheStream,
        "Введите адрес потока.",
    ),
    (
        Key::ServiceNetworkStreamsAreNotPlayedIn,
        "Эта сборка не воспроизводит сетевые потоки.",
    ),
    (
        Key::ServiceWindowsCannotReadWhatThis,
        "Эта система не может прочитать то, что передаёт этот адрес.",
    ),
    (
        Key::ServiceThisComputerCannotReadWhatThisAddress,
        "Этот компьютер не может прочитать то, что передаёт этот адрес.",
    ),
    (
        Key::ServiceChooseTheSlideshowImages,
        "Выберите изображения слайд-шоу.",
    ),
    (
        Key::ServiceSlideshowFoldersAreNotReadIn,
        "Эта сборка не читает папки слайд-шоу.",
    ),
    (
        Key::ServiceTheSlideshowFolderHoldsNoImage,
        "В папке слайд-шоу нет изображений.",
    ),
    (
        Key::ServiceTheImageCouldNotBeDecoded,
        "Не удалось декодировать изображение.",
    ),
    (
        Key::ServiceTheImageWasNotDecodedInto,
        "Не удалось загрузить изображение в память.",
    ),
    (
        Key::ServiceTheImageWasDecodedIntoA,
        "Изображение в формате, который слайд-шоу не может показать.",
    ),
    (
        Key::ServiceTheDecodedImageIsIncomplete,
        "Декодированное изображение неполное.",
    ),
    (Key::ServiceTheImageIsEmpty, "Изображение пустое."),
    (Key::ServiceChooseAVideoFile, "Выберите видеофайл."),
    (
        Key::ServiceTheCameraOrCaptureCardIs,
        "Камера или карта захвата не подключена.",
    ),
    (
        Key::ServiceAnotherApplicationIsUsingTheCamera,
        "Камеру или карту захвата использует другое приложение.",
    ),
    (
        Key::ServiceCameraAccessIsTurnedOffIn,
        "Доступ к камере выключен в настройках конфиденциальности системы.",
    ),
    (
        Key::ServiceTheDeviceOffersNoFormatThe,
        "У устройства нет формата, подходящего источнику.",
    ),
    (
        Key::ServiceTheDeviceCouldNotBeOpened,
        "Не удалось открыть устройство после нескольких попыток.",
    ),
    (
        Key::ServiceTheCameraOrCaptureCardStopped,
        "Камера или карта захвата остановилась; она открывается снова.",
    ),
    (
        Key::ServiceTheCameraOrCaptureCardCould,
        "Не удалось открыть камеру или карту захвата.",
    ),
    (
        Key::ServiceTheStingerFolderCouldNotBe,
        "Не удалось открыть папку стингера.",
    ),
    (
        Key::ServiceChooseTheFolderOfTheStinger,
        "Выберите папку с кадрами стингера, а не файл.",
    ),
    (
        Key::ServiceTheStingerFolderCouldNotBeRead,
        "Не удалось прочитать папку стингера.",
    ),
    (
        Key::ServiceTheStingerFolderHoldsNoPng,
        "В папке стингера нет кадров PNG, JPEG, BMP, GIF или WebP.",
    ),
    (
        Key::ServiceTheStingerHasFramesAtMost,
        "В стингере {count} {count:кадр|кадра|кадров}; воспроизводится не больше {most}.",
    ),
    (
        Key::ServiceStingerFrameIsXPixelsAnd,
        "Кадр стингера {number} имеет размер {width} x {height} пикселей, а первый — {first}: \
         размер всех кадров должен совпадать.",
    ),
    (
        Key::ServiceTheStingerFramesOfPixelsWould,
        "Для стингера из {count} {count:кадра|кадров|кадров} размером {size} пикселей нужно \
         {memory}\u{a0}МиБ памяти; можно не больше {most}\u{a0}МиБ.",
    ),
    (
        Key::ServiceChooseTheFolderOfTheStingerFrames,
        "выберите папку с кадрами стингера",
    ),
    (
        Key::ServiceThisOperatingSystemHasNoSupported,
        "Для этой операционной системы нет поддерживаемой виртуальной камеры.",
    ),
    (
        Key::ServiceOnLinuxTheCameraIsA,
        "В Linux камера — это устройство v4l2loopback, которое загружается вне Open Record.",
    ),
    (
        Key::ServiceV4l2loopbackIsNotLoaded,
        "Модуль v4l2loopback не загружен. Установите v4l2loopback и загрузите его командой: sudo \
         modprobe v4l2loopback exclusive_caps=1 card_label=\"Open Record\"",
    ),
    (
        Key::ServiceV4l2loopbackHasNoDevice,
        "Модуль v4l2loopback загружен, но у него нет устройства. Выгрузите его командой: sudo \
         modprobe -r v4l2loopback, затем загрузите командой: sudo modprobe v4l2loopback \
         exclusive_caps=1 card_label=\"Open Record\"",
    ),
    (
        Key::ServiceThisAccountMayNotWriteTo,
        "этой учётной записи нельзя записывать в {name}: это может разрешить администратор \
         компьютера",
    ),
    (
        Key::ServiceMacosTakesASignedCamera,
        "В macOS у Open Record нет виртуальной камеры: macOS принимает её только от приложения, \
         подписанного платным аккаунтом разработчика Apple, а у Open Record его нет.",
    ),
    (
        Key::ServiceTheStoreCopyHasNoCamera,
        "В версии из Microsoft Store нет виртуальной камеры: Windows принимает её только от \
         установщика. Она есть в версии с openrecord.studio.",
    ),
    (
        Key::ServiceTheVirtualCameraNeedsWindows11,
        "Виртуальная камера требует Windows 11, сборка 22000 или новее.",
    ),
    (
        Key::ServiceTheCameraIsNotInstalledYet,
        "Камера ещё не установлена.",
    ),
    (
        Key::ServiceTheCameraComponentIsMissingInstall,
        "Компонент камеры отсутствует. Установите его снова.",
    ),
    (
        Key::ServiceThisWindowsAccountIsNotSet,
        "Камера ещё не настроена для этой учётной записи Windows.",
    ),
    (
        Key::ServiceThisWindowsAccountCannotBeIdentified,
        "Не удалось определить эту учётную запись Windows.",
    ),
    (
        Key::ServiceMediaFoundationVirtualCamerasAreNot,
        "Виртуальные камеры Media Foundation недоступны в этом выпуске Windows ({detail}). Для \
         выпусков Windows N нужен Media Feature Pack.",
    ),
    (
        Key::ServiceWindowsDeniedCameraAccessTurnOn,
        "Windows запретила доступ к камере. Включите «Разрешить классическим приложениям доступ к \
         камере» в разделе «Параметры > Конфиденциальность и защита > Камера».",
    ),
    (
        Key::ServiceTheVirtualCameraNeeds64Bit,
        "Виртуальная камера требует 64-разрядную Windows 11.",
    ),
    (
        Key::ServiceOpenRecordCouldNotAskWindows,
        "Open Record не удалось запросить разрешение у Windows.",
    ),
    (
        Key::ServiceTheCameraComponentOfThisBuild,
        "Компонент камеры из этой сборки не работает на этом ПК.",
    ),
    (
        Key::ServiceThisWindowsAccountCannotBeGiven,
        "Этой учётной записи Windows нельзя предоставить камеру.",
    ),
    (
        Key::ServiceTheListeningDeviceDidNotStart,
        "Устройство прослушивания не запустилось.",
    ),
    (
        Key::ServiceNoListeningDeviceWasFound,
        "Устройство прослушивания не найдено.",
    ),
    (
        Key::ServiceTheListeningDeviceCouldNotBeOpened,
        "Не удалось открыть устройство прослушивания.",
    ),
    (
        Key::ServiceTheSoundOfThisVideoStopped,
        "Звук этого видео остановился.",
    ),
    (
        Key::ServiceOpenRecordCannotPlaySoundOn,
        "В этой системе Open Record пока не воспроизводит звук.",
    ),
    (
        Key::ServiceAPictureOfThisVideoCould,
        "Не удалось прочитать один из кадров этого видео.",
    ),
    (
        Key::ServiceThisPictureCouldNotBeRead,
        "Не удалось прочитать это изображение.",
    ),
    (
        Key::ServiceOpenRecordCannotPlayVideosOn,
        "В этой системе Open Record пока не воспроизводит видео.",
    ),
    (
        Key::ServiceClipsNeedMobile,
        "Для клипов с мобильного холста его нужно включить в разделе «Настройки > Видео».",
    ),
    (
        Key::ServiceClipOneCanvas,
        "Сохранён только один из двух холстов. {reason}",
    ),
    (
        Key::ServiceClipsNoDisk,
        "Здесь клипы нельзя хранить на диске: они остаются в памяти.",
    ),
    (
        Key::ServiceClipsDiskFailed,
        "Не удалось создать файл клипов: они остаются в памяти.",
    ),
    (
        Key::ServiceClipsDiskFull,
        "Диск заполнен: клипы остаются в памяти.",
    ),
    (
        Key::ServiceClipsNoFolder,
        "Папку мгновенной задержки нельзя использовать: клипы остаются в памяти. Выберите другую \
         на странице «Мгновенная задержка» в настройках.",
    ),
    (
        Key::ServiceClipsNeedGbOnDisk,
        "Клипам нужно {needed}\u{a0}ГБ на диске, а свободно {available}\u{a0}ГБ: они остаются в \
         памяти.",
    ),
    (
        Key::ServiceClipsNeedAnEncoder,
        "Для клипов без записи нужен кодировщик H.264 на видеокарте.",
    ),
    (
        Key::ServiceClipsCouldNotStart,
        "Не удалось запустить клипы.",
    ),
];
