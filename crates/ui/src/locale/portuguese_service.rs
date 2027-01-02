//! The Portuguese texts of `english_service.rs`.

use super::Key;

/// The keys of the sentences the services say through their ports with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (
        Key::ServiceImportingAndExportingScenesIsNot,
        "Importar e exportar cenas não está disponível nesta versão.",
    ),
    (
        Key::ServiceTheProgramViewIsNotAvailable,
        "A visualização do Programa não está disponível nesta versão.",
    ),
    (
        Key::ServiceThePreviewIsNotAvailableIn,
        "A prévia não está disponível nesta versão.",
    ),
    (
        Key::ServiceTheVirtualCameraIsNotAvailable,
        "A câmera virtual ainda não está disponível nesta versão.",
    ),
    (
        Key::ServiceTheDisplaysCannotBePicturedIn,
        "Esta versão não consegue mostrar imagens dos monitores.",
    ),
    (
        Key::ServiceRecordingIsNotAvailableInThis,
        "A gravação não está disponível nesta versão.",
    ),
    (
        Key::ServiceStreamingIsNotAvailableInThis,
        "A transmissão não está disponível nesta versão.",
    ),
    (
        Key::ServiceRecoveryIsNotAvailableInThis,
        "A recuperação não está disponível nesta versão.",
    ),
    (
        Key::ServiceAudioIsNotAvailableInThis,
        "O áudio não está disponível nesta versão.",
    ),
    (
        Key::ServiceProjectorsAreNotAvailableInThis,
        "Os projetores não estão disponíveis nesta versão.",
    ),
    (
        Key::ServiceEffectPresetsCannotBeExportedOr,
        "Não é possível exportar nem importar predefinições de efeitos nesta versão.",
    ),
    (
        Key::ServiceChoosingARecordingsFolderIsNot,
        "Escolher uma pasta de gravações não está disponível nesta versão.",
    ),
    (
        Key::ServiceSettingsAreNotSavedInThis,
        "As configurações não são salvas nesta sessão, por isso não podem ser \
         exportadas, importadas nem redefinidas.",
    ),
    (
        Key::ServiceNoStreamRunsSetADelay,
        "Nenhuma transmissão em andamento: defina um atraso antes de entrar ao vivo \
         para protegê-la desde o início.",
    ),
    (
        Key::ServiceTheDelayNeedsMoreThanItsLimitOnDisk,
        "O atraso precisa de {needed} GB em disco, mais que o limite de {most} GB: \
         escolha um atraso menor ou aumente o limite na página Atraso instantâneo das \
         configurações.",
    ),
    (
        Key::ServiceTheDelayNeedsMoreThanItsLimitOfMemory,
        "O atraso precisa de {needed} MB de memória, mais que o limite de {most} MB: \
         escolha um atraso menor, aumente o limite ou guarde-o em disco na página \
         Atraso instantâneo das configurações.",
    ),
    (
        Key::ServiceDisplayCaptureIsNotAvailableOn,
        "A captura de monitor ainda não está disponível neste sistema.",
    ),
    (
        Key::ServiceRecordingIsNotAvailableOnThis,
        "A gravação ainda não está disponível neste sistema.",
    ),
    (
        Key::ServiceThisBuildRecordsThePcCanvas,
        "Esta versão grava somente a tela PC.",
    ),
    (
        Key::ServiceThisBuildRecordsEveryAudioTrack,
        "Esta versão grava todas as faixas de áudio; escolha Todas as faixas na página \
         Gravação.",
    ),
    (
        Key::ServiceThisEncoderRecordsThePcCanvas,
        "Este codificador grava somente a tela PC.",
    ),
    (
        Key::ServiceThisEncoderRecordsMp4Only,
        "Este codificador grava somente em MP4.",
    ),
    (
        Key::ServiceThisCannotBeDoneHere,
        "não é possível fazer isso aqui",
    ),
    (
        Key::ServiceNotImplementedOnThisPlatform,
        "ainda não disponível neste sistema: {what}",
    ),
    (Key::ServiceStorageFailed, "falha ao salvar: {error}"),
    (
        Key::ServiceCouldNotReadTheSavedAppearance,
        "Não foi possível ler a aparência salva, então o padrão será usado: {error}.",
    ),
    (Key::ServiceOperationCancelled, "operação cancelada"),
    (
        Key::ServiceDisplayCaptureNeedsANewerWindows,
        "A captura de monitor precisa de uma versão mais recente do Windows.",
    ),
    (
        Key::ServiceARecordingThreadFailed,
        "A gravação foi interrompida por uma falha interna.",
    ),
    (
        Key::ServiceTheRecordingHasNotStartedYet,
        "A gravação ainda não começou; tente de novo em instantes.",
    ),
    (
        Key::ServiceTheRecordingCouldNotResume,
        "Não foi possível retomar a gravação.",
    ),
    (Key::ServiceNoDisplayToRecord, "Nenhum monitor para gravar."),
    (
        Key::ServiceTheCanvasCouldNotBeMade,
        "Não foi possível criar a tela.",
    ),
    (
        Key::ServiceTheFolderMayNotBeWritten,
        "Sem permissão para gravar na pasta.",
    ),
    (Key::ServiceTheDiskIsFull, "O disco está cheio."),
    (
        Key::ServiceTheFileCouldNotBeCreated,
        "Não foi possível criar o arquivo.",
    ),
    (
        Key::ServiceTheDisplayCaptureFailed,
        "A captura do monitor falhou.",
    ),
    (
        Key::ServiceTheEncoderCouldNotStart,
        "Não foi possível iniciar o codificador.",
    ),
    (
        Key::ServiceOneEncoderMoreCouldNotStart,
        "Não foi possível iniciar o codificador: feche outros aplicativos que gravam \
         ou transmitem, ou desative uma tela de que você não precisa, e tente de novo.",
    ),
    (
        Key::ServiceTheEncoderCouldNotOpen,
        "Não foi possível abrir o codificador.",
    ),
    (
        Key::ServiceTheFileCouldNotBeWritten,
        "Não foi possível gravar o arquivo.",
    ),
    (
        Key::ServiceTheThreadsCouldNotStart,
        "Não foi possível iniciar as tarefas internas.",
    ),
    (
        Key::ServiceTheSettingsAreNotValid,
        "As configurações não são válidas.",
    ),
    (
        Key::ServiceTheNameHasAnotherFileType,
        "O nome tem outro tipo de arquivo.",
    ),
    (
        Key::ServicePrimaryDisplayAtFps,
        "Monitor principal, {size} a {fps} fps, {codec} ({encoder}).",
    ),
    (
        Key::ServiceTheActiveSceneAtFps,
        "Cena ativa, {size} a {fps} fps, {codec} ({encoder}).",
    ),
    (Key::ServiceSoftware, "software"),
    (
        Key::ServiceCannotHoldSound,
        "{container} não aceita som {codec}.",
    ),
    (
        Key::ServiceCannotHoldVideo,
        "{container} não aceita vídeo {codec}.",
    ),
    (
        Key::ServiceTheRecordingCouldNotStart,
        "Não foi possível iniciar a gravação.",
    ),
    (
        Key::ServicePauseIsNotAvailableWhileLive,
        "A pausa não está disponível durante a transmissão ao vivo.",
    ),
    (
        Key::ServiceTheSceneShowsNothingTheRecording,
        "A cena não mostra nada: a gravação fica preta.",
    ),
    (
        Key::ServiceNoSourceOfTheSceneIs,
        "Nenhuma fonte da cena foi desenhada ainda: a gravação fica preta.",
    ),
    (
        Key::ServiceTheVendorsEncoderGaveWayToMicrosofts,
        "O codificador da placa de vídeo {vendor} não abriu: o codificador H.264 por \
         software será usado no lugar.",
    ),
    (
        Key::ServiceTheVendorsEncoderGaveWayToAv1,
        "O codificador da placa de vídeo {vendor} não abriu: o codificador AV1 por \
         software será usado no lugar.",
    ),
    (
        Key::ServiceTheChosenCardIsNotThere,
        "A placa de vídeo escolhida nas configurações não foi encontrada: a escolha \
         automática será usada no lugar.",
    ),
    (
        Key::ServiceTheCardsEncoderGaveWayToMicrosofts,
        "O codificador da placa de vídeo não abriu: o codificador H.264 por software \
         será usado no lugar.",
    ),
    (
        Key::ServiceTheCardsEncoderGaveWayToAv1,
        "O codificador da placa de vídeo não abriu: o codificador AV1 por software \
         será usado no lugar.",
    ),
    (
        Key::ServiceMicrosoftsEncoderGaveWayToAv1,
        "O codificador H.264 por software não abriu: o codificador AV1 por software \
         será usado no lugar.",
    ),
    (
        Key::ServiceRecordingOnTheStreamEncoderThe,
        "Gravando com o codificador da transmissão: o arquivo recebe os mesmos pacotes \
         transmitidos.",
    ),
    (
        Key::ServiceRecordingInVp9OnAnEncoder,
        "Gravando em VP9 com um codificador próprio.",
    ),
    (
        Key::ServiceVp9HasNoWorkingEncoderOn,
        "Nenhum codificador VP9 funciona neste computador: gravando no codec de sempre.",
    ),
    (
        Key::ServiceNoVp9EncoderWorksHere,
        "Nenhum codificador VP9 funciona aqui.",
    ),
    (
        Key::ServiceRecordingInAv1OnAnEncoder,
        "Gravando em AV1 com um codificador próprio.",
    ),
    (
        Key::ServiceAv1HasNoWorkingEncoderOn,
        "Nenhum codificador AV1 funciona neste computador: gravando no codec de sempre.",
    ),
    (
        Key::ServiceNoAv1EncoderWorksHere,
        "Nenhum codificador AV1 funciona aqui.",
    ),
    (
        Key::ServiceNoSceneIsOnAirOn,
        "Nenhuma cena está no ar nesta tela: adicione uma cena primeiro.",
    ),
    (
        Key::ServiceTheEncoderRefusesASetting,
        "O codificador recusou uma configuração.",
    ),
    (
        Key::Service1SourceOfTheSceneIs,
        "1 fonte da cena não está sendo desenhada.",
    ),
    (
        Key::ServiceSourcesOfTheSceneAreNot,
        "{count} fontes da cena não estão sendo desenhadas.",
    ),
    (
        Key::ServiceRecordingWithoutSoundNoAudioOn,
        "Gravando sem som: não há áudio neste sistema.",
    ),
    (
        Key::ServiceRecordingWithoutSoundAudioDidNot,
        "Gravando sem som: o áudio não iniciou.",
    ),
    (
        Key::ServiceRecordingWithoutSoundAudioIsStill,
        "Gravando sem som: o áudio ainda está iniciando.",
    ),
    (
        Key::ServiceRecordingWithoutSoundAudioHasStopped,
        "Gravando sem som: o áudio parou.",
    ),
    (
        Key::ServiceRecordingWithoutSoundTheRoutingIs,
        "Gravando sem som: o roteamento não é válido.",
    ),
    (
        Key::ServiceRecordingWithoutSoundTheTracksFailed,
        "Gravando sem som: as faixas falharam.",
    ),
    (
        Key::ServiceARecordingIsAlreadyStartingRunning,
        "uma gravação já está iniciando, em andamento ou parando",
    ),
    (
        Key::ServiceNothingIsBeingRecorded,
        "nada está sendo gravado",
    ),
    (Key::ServiceTheFileAlreadyExists, "o arquivo já existe"),
    (
        Key::ServiceThisRecordingCannotBePaused,
        "Esta gravação não pode ser pausada.",
    ),
    (
        Key::ServiceTheRecordingEndedWithAnError,
        "A gravação terminou com um erro; o arquivo foi mantido.",
    ),
    (
        Key::ServiceNothingWasRecordedStopped,
        "Nada foi gravado: parou antes da primeira imagem.",
    ),
    (
        Key::ServiceEveryNameIsTakenTryAgain,
        "Todos os nomes já estão em uso; tente de novo.",
    ),
    (
        Key::ServiceTheCanvasIsNotRecorded,
        "A tela {name} não está sendo gravada: {error}",
    ),
    (
        Key::ServiceCouldNotStartRecording,
        "Não foi possível iniciar a gravação: {error}",
    ),
    (
        Key::ServiceCouldNotStopRecording,
        "Não foi possível parar a gravação: {reason}",
    ),
    (
        Key::ServiceTheRecordingStoppedBecauseItsFile,
        "A gravação parou porque não foi possível escrever o arquivo.",
    ),
    (
        Key::ServiceTheRecordingStoppedBecauseItsFileCould,
        "A gravação parou porque não foi possível escrever o arquivo; o que já estava \
         gravado foi mantido.",
    ),
    (
        Key::ServiceTheRecordingStoppedBecauseItsDisk,
        "A gravação parou porque o disco deixou de receber dados, para que a \
         transmissão pudesse continuar; o que já estava gravado foi mantido.",
    ),
    (
        Key::ServiceTheRecordingStoppedBecauseTheCapture,
        "A gravação parou porque a captura ou o codificador falhou; o que já estava \
         gravado foi mantido.",
    ),
    (
        Key::ServiceTheRecordingHasNoFrameYet,
        "a gravação ainda não tem nenhum quadro",
    ),
    (
        Key::ServiceTheRecordingIsPausedAlready,
        "a gravação já está pausada",
    ),
    (
        Key::ServiceTheRecordingIsNotPaused,
        "a gravação não está pausada",
    ),
    (
        Key::ServiceTheTimeCannotBePlacedOn,
        "esse instante não corresponde a nenhum quadro",
    ),
    (
        Key::ServiceTheRecordingFolderIsNotKnown,
        "A pasta da gravação não é conhecida.",
    ),
    (
        Key::ServiceTheChannelsCouldNotBeRead,
        "Não foi possível ler os canais.",
    ),
    (
        Key::ServiceTheStreamCouldNotStart,
        "Não foi possível iniciar a transmissão.",
    ),
    (
        Key::ServiceResumeTheRecordingBeforeGoingLive,
        "Retome a gravação antes de entrar ao vivo.",
    ),
    (
        Key::ServiceTheChannelCouldNotBeConnected,
        "Não foi possível reconectar o canal.",
    ),
    (
        Key::ServiceTheRelaySettingsCouldNotBe,
        "Não foi possível ler as configurações do relay.",
    ),
    (
        Key::ServiceThatChannelIsAlreadyOn,
        "Esse canal já está ativado.",
    ),
    (
        Key::ServiceThatChannelIsNotPartOf,
        "Esse canal não faz parte desta transmissão; ele entra na próxima vez que você \
         entrar ao vivo.",
    ),
    (
        Key::ServiceTheChannelCouldNotBeStopped,
        "Não foi possível parar o canal: encerre a transmissão para pará-lo.",
    ),
    (
        Key::ServiceTheStreamGoesThroughYourRelay,
        "A transmissão passa pelo seu relay: ative ou desative os canais por lá.",
    ),
    (
        Key::ServiceCouldNotGoLive,
        "Não foi possível entrar ao vivo: {error}",
    ),
    (
        Key::ServiceAStreamIsAlreadyStartingRunning,
        "uma transmissão já está iniciando, em andamento ou parando",
    ),
    (
        Key::ServiceNoStreamIsRunning,
        "nenhuma transmissão em andamento",
    ),
    (Key::ServiceTurnOnAChannelFirst, "Ative um canal primeiro."),
    (Key::ServiceAddASceneFirst, "Adicione uma cena primeiro."),
    (
        Key::ServiceThatChannelHasNotFailed,
        "Esse canal não falhou.",
    ),
    (
        Key::ServiceThisStreamCannotStopOrStart,
        "Esta transmissão não consegue parar nem iniciar um canal sozinho.",
    ),
    (
        Key::ServiceTheStreamStoppedBecauseTheCapture,
        "A transmissão parou porque a captura ou o codificador falhou.",
    ),
    (
        Key::ServiceTheCanvasCannotStream,
        "A tela {name} não pode ser transmitida: {reason}.",
    ),
    (
        Key::ServiceItsStreamCouldNotStart,
        "não foi possível iniciar a transmissão dela",
    ),
    (
        Key::ServiceTheChosenCanvasNoLongerExists,
        "a tela escolhida não existe mais",
    ),
    (
        Key::ServiceTheChosenCanvasIsTurnedOff,
        "a tela escolhida está desativada em Configurações > Vídeo",
    ),
    (
        Key::ServiceThisBuildComposesOneCanvasOnly,
        "esta versão monta somente uma tela",
    ),
    (
        Key::ServiceTheCanvasesCouldNotBeRead,
        "não foi possível ler as telas",
    ),
    (Key::ServiceTooManyCanvases, "telas demais"),
    (
        Key::ServiceThisEncoderCannotChangeItsBitrate,
        "Este codificador não consegue mudar a taxa de bits enquanto grava, por isso \
         não pode transmitir ao mesmo tempo.",
    ),
    (
        Key::ServiceTheEncoderCouldNotChangeIts,
        "O codificador não conseguiu mudar a taxa de bits.",
    ),
    (
        Key::ServiceTheProgramPipelineHasEnded,
        "O processamento do programa foi encerrado.",
    ),
    (
        Key::ServiceTheProgramPipelineEnded,
        "o processamento do programa foi encerrado",
    ),
    (
        Key::ServiceARecordingIsAlreadyRunning,
        "já existe uma gravação em andamento",
    ),
    (
        Key::ServiceAStreamIsAlreadyRunning,
        "já existe uma transmissão em andamento",
    ),
    (
        Key::ServiceARecordingCannotPauseWhileLive,
        "não é possível pausar uma gravação durante a transmissão ao vivo",
    ),
    (Key::ServiceTheRecordingIsPaused, "a gravação está pausada"),
    (
        Key::ServiceTheDelayIsFixedWhileThe,
        "O atraso é fixo durante a transmissão: pare a transmissão para mudá-lo.",
    ),
    (
        Key::ServiceTheStreamStartedWithoutADelay,
        "A transmissão começou sem atraso: pare, defina o atraso e entre ao vivo de \
         novo.",
    ),
    (
        Key::ServiceEmergencyProtectionHoldsEveryChannelBack,
        "A proteção de emergência está segurando todos os canais: volte ao vivo ou \
         defina um atraso para todos primeiro.",
    ),
    (
        Key::ServiceYourRelayGivesAllItsChannels,
        "Seu relay aplica o mesmo atraso a todos os canais: defina-o para todos.",
    ),
    (
        Key::ServiceThisChannelIsFinishingWhatIt,
        "Este canal está terminando de enviar o que guardou: o atraso não pode mais \
         mudar.",
    ),
    (
        Key::ServiceThisChannelIsNoLongerIn,
        "Este canal não está mais na sua lista.",
    ),
    (
        Key::ServiceTooManyChannelsToGiveEach,
        "Há canais demais para dar um atraso próprio a cada um.",
    ),
    (
        Key::ServiceTheDelaySettingCouldNotBe,
        "Não foi possível ler ou salvar a configuração do atraso.",
    ),
    (
        Key::ServiceTheStorageSettingsOfTheDelay,
        "Não foi possível ler as configurações de armazenamento do atraso.",
    ),
    (
        Key::ServiceTheStreamEndedBecauseEveryChannel,
        "A transmissão terminou porque todos os canais falharam.",
    ),
    (
        Key::ServiceThisStreamIsNotDelayed,
        "Esta transmissão não tem atraso.",
    ),
    (
        Key::ServiceTheStreamIsStartingChangeThe,
        "A transmissão está iniciando: mude o atraso quando ela estiver em andamento.",
    ),
    (
        Key::ServiceThisStreamCannotBeDelayedWhile,
        "Não é possível atrasar esta transmissão em andamento: pare, defina o atraso e \
         entre ao vivo de novo.",
    ),
    (
        Key::ServiceTheStreamIsFinishingWhatIt,
        "A transmissão está terminando de enviar o que guardou: o atraso não pode mais \
         mudar.",
    ),
    (
        Key::ServiceTheDelayCouldNotStart,
        "Não foi possível iniciar o atraso.",
    ),
    (
        Key::ServiceNoFolderCanHoldTheDelay,
        "Nenhuma pasta pode guardar o atraso: escolha uma na página Atraso instantâneo \
         das configurações.",
    ),
    (
        Key::ServiceTheFolderForTheDelayCould,
        "Não foi possível ler a pasta do atraso.",
    ),
    (
        Key::ServiceTheDelayNeedsGbOnDisk,
        "O atraso precisa de {needed} GB em disco e há {available} GB livres: escolha \
         um atraso menor ou outra pasta na página Atraso instantâneo das configurações.",
    ),
    (
        Key::ServiceTheDelayIsTooLongFor,
        "O atraso é longo demais para o arquivo.",
    ),
    (
        Key::ServiceMarksAreForADelayedStream,
        "As marcações são para transmissões com atraso: entre ao vivo com atraso e \
         marque o que você joga.",
    ),
    (
        Key::ServiceTheReplayBufferIsOff,
        "O buffer de replay está desativado.",
    ),
    (
        Key::ServiceTheReplayBufferHoldsNothingYet,
        "O buffer de replay ainda está vazio: grave, entre ao vivo ou mantenha os \
         clipes prontos primeiro.",
    ),
    (
        Key::ServiceTheReplayBufferKeepsTheCanvas,
        "O buffer de replay guarda somente a tela {name}: grave ou transmita essa tela \
         primeiro.",
    ),
    (
        Key::ServiceTheReplayBufferHoldsNothingTo,
        "O buffer de replay ainda não tem nada para salvar.",
    ),
    (
        Key::ServiceThereIsNotEnoughFreeDisk,
        "Não há espaço livre suficiente em disco para o replay.",
    ),
    (
        Key::ServiceTooManyReplaysHaveTheSame,
        "Há replays demais com o mesmo nome.",
    ),
    (
        Key::ServiceTheDiskFilledUpWhileThe,
        "O disco encheu enquanto o replay era salvo, por isso ele não foi mantido: \
         libere espaço e salve de novo.",
    ),
    (
        Key::ServiceTheClipSettingsCouldNotBeRead,
        "Não foi possível ler as configurações dos clipes.",
    ),
    (
        Key::ServiceTheReplayCouldNotBeWritten,
        "Não foi possível gravar o replay.",
    ),
    (
        Key::ServiceThereIsNoProgramPictureTo,
        "Ainda não há imagem do programa para salvar: ela vem da prévia da tela PC, \
         então ative a prévia e deixe-a visível.",
    ),
    (
        Key::ServiceTheProgramPictureCannotBeSaved,
        "Não é possível salvar a imagem do programa.",
    ),
    (
        Key::ServiceThereIsNotEnoughFreeDiskSpace,
        "Não há espaço livre suficiente em disco para a captura de tela.",
    ),
    (
        Key::ServiceTheFrameCannotBeSavedAs,
        "Não é possível salvar o quadro como imagem.",
    ),
    (
        Key::ServiceTooManyScreenshotsHaveTheSame,
        "Há capturas de tela demais com o mesmo nome.",
    ),
    (
        Key::ServiceTheImageCouldNotBeWritten,
        "Não foi possível gravar a imagem.",
    ),
    (
        Key::ServiceTheFolderOrItsDriveIs,
        "A pasta ou a unidade dela não está disponível.",
    ),
    (
        Key::ServiceTheFolderIsNotAvailable,
        "A pasta não está disponível.",
    ),
    (
        Key::ServiceNoPermissionForTheFolder,
        "Sem permissão para a pasta.",
    ),
    (
        Key::ServiceWindowsProtectsThisFolder,
        "O Windows protege esta pasta.",
    ),
    (
        Key::ServiceFreeSpaceCouldNotBeRead,
        "Não foi possível verificar o espaço livre.",
    ),
    (
        Key::ServiceTheRecordingsCouldNotBeListed,
        "Não foi possível listar as gravações: {reason}.",
    ),
    (
        Key::ServiceThisRecordingIsStillBeingWritten,
        "Esta gravação ainda está sendo escrita.",
    ),
    (
        Key::ServiceThisRecordingCannotBeConvertedTo,
        "Esta gravação não pode ser convertida para esse formato.",
    ),
    (
        Key::ServiceThisRecordingFormatCannotBeConverted,
        "O formato desta gravação não pode ser convertido.",
    ),
    (
        Key::ServiceTheRecordingIsNotCompleteRepair,
        "A gravação não está completa; repare-a primeiro.",
    ),
    (
        Key::ServiceTheRecordingHasAGapAnd,
        "A gravação tem uma lacuna e não pode ser convertida.",
    ),
    (
        Key::ServiceTheRecordingCouldNotBeRead,
        "Não foi possível ler a gravação.",
    ),
    (
        Key::ServiceTooManyConvertedCopiesHaveThe,
        "Há cópias convertidas demais com o mesmo nome.",
    ),
    (
        Key::ServiceTheConversionWasCancelled,
        "A conversão foi cancelada.",
    ),
    (
        Key::ServiceTheRecordingChangedTryAgain,
        "A gravação mudou; tente de novo.",
    ),
    (
        Key::ServiceTheConvertedFileCouldNotBe,
        "Não foi possível gravar o arquivo convertido.",
    ),
    (
        Key::ServiceEditOtherSettings,
        "Este vídeo foi codificado com configurações diferentes das atuais.",
    ),
    (
        Key::ServiceEditNotHere,
        "Ainda não é possível recodificar as imagens neste sistema.",
    ),
    (
        Key::ServiceEditNoEncoder,
        "O codificador não conseguiu recodificar as imagens.",
    ),
    (
        Key::ServiceEditHdr,
        "Um vídeo HDR só pode ser cortado em um quadro-chave.",
    ),
    (Key::ServiceEditAlreadyTall, "Este vídeo já é vertical."),
    (
        Key::ServiceEditOtherPictures,
        "Não foi possível ler as imagens deste vídeo uma a uma.",
    ),
    (
        Key::ServiceThereIsNotEnoughFreeDiskSpaceTo,
        "Não há espaço livre suficiente em disco para converter a gravação.",
    ),
    (
        Key::ServiceFreeSpaceFellUnderTheStop,
        "O espaço livre caiu abaixo do limite de parada, então a conversão parou e a \
         cópia incompleta foi removida; a gravação não foi alterada.",
    ),
    (
        Key::ServiceThereIsNotEnoughFreeDiskSpaceToExport,
        "Não há espaço livre suficiente em disco para exportar as faixas separadas.",
    ),
    (
        Key::ServiceFreeSpaceFellUnderTheStopLevel,
        "O espaço livre caiu abaixo do limite de parada, então a exportação parou e os \
         arquivos incompletos foram removidos; a gravação não foi alterada.",
    ),
    (
        Key::ServiceOpenRecordCannotDecodeTracksYet,
        "O Open Record ainda não consegue decodificar faixas {codec}.",
    ),
    (
        Key::ServiceThisTrackCannotBeDecoded,
        "Esta faixa {codec} não pode ser decodificada: {what}.",
    ),
    (
        Key::ServiceThisRecordingFormatCannotBeRead,
        "O formato desta gravação não pode ser lido para exportação.",
    ),
    (
        Key::ServiceTheRecordingHasNoAudioTrack,
        "A gravação não tem faixa de áudio.",
    ),
    (
        Key::ServiceNoAudioTrackCanBeExported,
        "Nenhuma faixa de áudio pode ser exportada: {reason}",
    ),
    (
        Key::ServiceTooManyStemFoldersHaveThe,
        "Há pastas de faixas separadas demais com o mesmo nome.",
    ),
    (
        Key::ServiceTheExportWasCancelled,
        "A exportação foi cancelada.",
    ),
    (
        Key::ServiceATrackCouldNotBeDecoded,
        "Não foi possível decodificar uma faixa.",
    ),
    (
        Key::ServiceTheStemsCouldNotBeWritten,
        "Não foi possível gravar as faixas separadas.",
    ),
    (
        Key::ServiceMovingFilesToTheTrashIs,
        "Mover arquivos para a Lixeira ainda não está disponível no {system}.",
    ),
    (
        Key::ServiceTheFileIsNoLongerThere,
        "O arquivo não está mais lá.",
    ),
    (Key::ServiceTheFileWasKept, "O arquivo foi mantido."),
    (
        Key::ServiceThisDriveHasNoRecycleBin,
        "Esta unidade não tem Lixeira: o Open Record não vai excluir o arquivo. Exclua \
         você mesmo se não quiser mais o arquivo.",
    ),
    (
        Key::ServiceTheRecycleBinOfThisDrive,
        "A Lixeira desta unidade exclui os arquivos na hora: o Open Record não vai \
         excluir o arquivo. Exclua você mesmo se não quiser mais o arquivo.",
    ),
    (
        Key::ServiceTheFileIsLargerThanThe,
        "O arquivo é grande demais para a Lixeira desta unidade: o Open Record não vai \
         excluí-lo. Exclua você mesmo se não quiser mais o arquivo.",
    ),
    (
        Key::ServiceThisFileCannotGoToThe,
        "Este arquivo não pode ir para a Lixeira: o Open Record não vai excluí-lo. \
         Exclua você mesmo se não quiser mais o arquivo.",
    ),
    (
        Key::ServiceTheSystemRemovedTheFileFor,
        "O sistema excluiu o arquivo definitivamente em vez de movê-lo para a Lixeira.",
    ),
    (
        Key::ServiceTheSystemDidNotMoveThe,
        "O sistema não moveu o arquivo. Ele pode estar aberto em outro programa.",
    ),
    (
        Key::ServiceAnotherRecoveryStepIsStillRunning,
        "outra etapa da recuperação ainda está em andamento",
    ),
    (
        Key::ServiceTheRecordingFileIsMissing,
        "o arquivo da gravação não foi encontrado",
    ),
    (
        Key::ServiceTheRecordingFileCouldNotBe,
        "não foi possível ler o arquivo da gravação",
    ),
    (Key::ServiceTheFileIsEmpty, "o arquivo está vazio"),
    (
        Key::ServiceTheFileEndsBeforeItsHeader,
        "o arquivo termina antes de o cabeçalho ter sido totalmente escrito",
    ),
    (
        Key::ServiceTheFileHeaderIsDamaged,
        "o cabeçalho do arquivo está danificado",
    ),
    (
        Key::ServiceTheFileIsNotAFragmented,
        "o arquivo não é uma gravação fragmentada",
    ),
    (
        Key::ServiceTheFileIsAClassicMp4,
        "o arquivo é um MP4 ou MOV clássico, cujo índice só é escrito no final, e esse \
         índice nunca foi escrito",
    ),
    (
        Key::ServiceNoFragmentWasCompletelyWritten,
        "nenhum fragmento foi totalmente escrito",
    ),
    (
        Key::ServiceTheRecordingUsesAFormatRecovery,
        "a gravação usa um formato que a recuperação não suporta",
    ),
    (
        Key::ServiceItIsCompleteAndWasStopped,
        "está completa e foi encerrada corretamente",
    ),
    (
        Key::ServiceItIsNotAnOpenRecord,
        "não é uma gravação do Open Record",
    ),
    (
        Key::ServiceItDoesNotReadAsComplete,
        "não consta mais como completa",
    ),
    (Key::ServiceNotEnoughFreeSpace, "espaço livre insuficiente"),
    (
        Key::ServiceTheCopyDoesNotMatchThe,
        "a cópia “{copy}” não corresponde à gravação",
    ),
    (
        Key::ServiceTheCopyCouldNotBeChecked,
        "não foi possível verificar a cópia “{copy}”: {error}",
    ),
    (
        Key::ServiceTheCopyWasNotChecked,
        "a cópia “{copy}” não foi verificada",
    ),
    (
        Key::ServiceTheFolderCouldNotBeRead,
        "não foi possível ler a pasta “{folder}” ({error})",
    ),
    (
        Key::ServiceTheFolderCouldNotBeReadNamed,
        "não foi possível ler a pasta",
    ),
    (Key::ServicePermissionDenied, "permissão negada"),
    (
        Key::ServiceThisRecordingIsNoLongerListed,
        "esta gravação não está mais na lista; verifique a lista de novo",
    ),
    (
        Key::ServiceThisRecordingCannotBeRepaired,
        "esta gravação não pode ser reparada",
    ),
    (
        Key::ServiceThisRecordingWasAlreadyRepaired,
        "esta gravação já foi reparada",
    ),
    (
        Key::ServiceTheOriginalCanOnlyBeRemoved,
        "o original só pode ser removido depois de um reparo verificado",
    ),
    (
        Key::ServiceTheQuestionNoLongerMatchesThe,
        "a pergunta não corresponde mais à cópia; confirme de novo",
    ),
    (Key::ServiceItIsBeingRecorded, "está sendo gravada"),
    (
        Key::ServiceOnlyACompleteRecordingCanBe,
        "somente uma gravação completa pode ser mantida como está",
    ),
    (
        Key::ServiceThisRecordingWasAlreadyKeptAs,
        "esta gravação já foi mantida como está",
    ),
    (
        Key::ServiceOnlyARecordingNothingCanBe,
        "somente uma gravação da qual nada pode ser recuperado pode ser dispensada",
    ),
    (
        Key::ServiceNoShorterPartOfItIs,
        "nenhuma parte menor dela está confirmada como salva em disco",
    ),
    (Key::ServiceCanBeKept, "Pode ser mantido: {content}."),
    (
        Key::ServiceConfirmedAsSavedToDisk,
        "Confirmado como salvo em disco: {duration}.",
    ),
    (
        Key::ServiceRepairedCopiesMadeEarlier,
        "Cópias reparadas feitas antes: {names}.",
    ),
    (
        Key::ServiceInFragments,
        "{duration} em {count} fragmentos, {size}",
    ),
    (Key::ServiceIn1Fragment, "{duration} em 1 fragmento, {size}"),
    (Key::ServiceBytes, "{count} bytes"),
    (Key::ServiceKb, "{count} KB"),
    (Key::ServiceMb, "{count} MB"),
    (Key::ServiceGb, "{count} GB"),
    (Key::ServiceTb, "{count} TB"),
    (
        Key::ServiceLostAtLeastFramesStillBeing,
        "Perdido: pelo menos {duration}. Os quadros que ainda estavam sendo \
         codificados no momento da falha nunca chegaram ao arquivo.",
    ),
    (
        Key::ServiceLostAtLeastInTheLast,
        "Perdido: pelo menos {duration}, nos últimos {size} do arquivo. Os quadros que \
         ainda estavam sendo codificados no momento da falha nunca chegaram ao arquivo.",
    ),
    (
        Key::ServiceLostTheLastOfTheFile,
        "Perdido: os últimos {size} do arquivo; não se sabe quanto tempo duravam. Os \
         quadros que ainda estavam sendo codificados no momento da falha nunca \
         chegaram ao arquivo.",
    ),
    (
        Key::ServiceTheLastWereWrittenButNot,
        "O trecho final de {duration} foi escrito, mas não confirmado como salvo em \
         disco; ele pode ter danos se o computador ficou sem energia.",
    ),
    (
        Key::ServiceTheFileLastsButItsJournal,
        "O arquivo dura {found}, mas o diário dele registrou {expected}.",
    ),
    (
        Key::ServiceAnEarlierRepairWasInterruptedAnd,
        "Um reparo anterior foi interrompido e deixou 1 arquivo incompleto; o próximo \
         reparo o remove.",
    ),
    (
        Key::ServiceAnEarlierRepairWasInterruptedAndLeft,
        "Um reparo anterior foi interrompido e deixou {count} arquivos incompletos; o \
         próximo reparo os remove.",
    ),
    (
        Key::ServiceTheFileCouldNotBeRead,
        "Não foi possível ler o arquivo ({cause}).",
    ),
    (
        Key::ServiceTheRecoveryJournalIsDamagedAnd,
        "O diário de recuperação está danificado e foi ignorado; o arquivo foi \
         verificado sozinho.",
    ),
    (
        Key::ServiceTheRecoveryJournalCouldNotBe,
        "Não foi possível ler o diário de recuperação e ele foi ignorado; o arquivo \
         foi verificado sozinho.",
    ),
    (
        Key::ServicePartOfTheRecoveryJournalIs,
        "Parte do diário de recuperação está danificada; somente os registros \
         anteriores ao dano foram usados.",
    ),
    (
        Key::ServiceTheRecoveryJournalNamesADifferent,
        "O diário de recuperação indica outro arquivo e foi ignorado; o arquivo foi \
         verificado sozinho.",
    ),
    (
        Key::ServiceTheRecoveryJournalSaysMoreWas,
        "O diário de recuperação indica que foi salvo em disco mais do que o arquivo \
         tem agora; o disco pode ter perdido dados.",
    ),
    (
        Key::ServiceTheRecoveryJournalDoesNotMatch,
        "O diário de recuperação não corresponde ao arquivo; o arquivo foi verificado \
         sozinho.",
    ),
    (
        Key::ServiceTheRecordingWasStoppedCleanlyBut,
        "A gravação foi encerrada corretamente, mas o arquivo não corresponde mais ao \
         que foi escrito; ele pode ter sido cortado ou alterado depois.",
    ),
    (
        Key::ServiceThisFileChangedAFewSeconds,
        "Este arquivo mudou há alguns segundos e ainda pode estar sendo gravado.",
    ),
    (
        Key::ServiceItWasDismissedEarlierButIt,
        "Ela tinha sido dispensada, mas mudou desde então ou agora pode ser recuperada, por isso voltou à lista.",
    ),
    (
        Key::ServiceANoteThatItWasDismissed,
        "Não foi possível ler a anotação de que ela tinha sido dispensada, por isso ela voltou à lista.",
    ),
    (
        Key::ServiceTheFileEndsInTheMiddle,
        "O arquivo termina no meio de um fragmento: os últimos {size} não estavam \
         completos.",
    ),
    (
        Key::ServiceTheFragmentIndexAtTheEnd,
        "O índice de fragmentos no final do arquivo está danificado; os {size} dele \
         não são usados. Todos os fragmentos anteriores estão completos.",
    ),
    (
        Key::ServiceThisRecordingShowsTheDisplay,
        "Esta gravação mostra o monitor, não a cena: pare e grave de novo.",
    ),
    (
        Key::ServiceRecoveryNotRepairable,
        "“{name}” não pode ser reparado nem validado: {reason}",
    ),
    (
        Key::ServiceRecoveryNothingConfirmed,
        "nada em “{name}” está confirmado como salvo em disco; em vez disso, repare \
         todos os fragmentos completos",
    ),
    (
        Key::ServiceRecoveryChangedSinceScan,
        "“{name}” mudou desde a verificação; verifique a pasta de novo",
    ),
    (
        Key::ServiceRecoveryNoSpace,
        "espaço livre insuficiente: a cópia precisa de {size} com a margem de \
         segurança, e há {free} livres",
    ),
    (
        Key::ServiceRecoveryFreeSpaceUnknown,
        "não foi possível verificar o espaço livre da pasta “{name}” ({reason})",
    ),
    (
        Key::ServiceRecoveryNoCopyName,
        "todos os nomes para uma cópia reparada de “{name}” já estão em uso",
    ),
    (Key::ServiceRecoveryCancelled, "a operação foi cancelada"),
    (
        Key::ServiceRecoveryNotACopy,
        "“{name}” não é uma cópia reparada desta gravação",
    ),
    (
        Key::ServiceRecoveryCopyRemoved,
        "a cópia “{name}” não passou na verificação depois de escrita e foi removida",
    ),
    (
        Key::ServiceRecoveryNotValidated,
        "“{name}” não foi validado com sucesso nesta sessão; valide-o primeiro",
    ),
    (
        Key::ServiceRecoveryChangedSinceCheck,
        "“{name}” mudou desde a validação; valide-o de novo",
    ),
    (
        Key::ServiceRecoveryMayStillRecord,
        "“{name}” mudou há alguns segundos e ainda pode estar sendo gravado; nada foi removido",
    ),
    (
        Key::ServiceRecoveryNotDismissable,
        "“{name}” não pode ser dispensado: {reason}",
    ),
    (
        Key::ServiceRecoveryDismissUnsupported,
        "não é possível dispensar gravações aqui",
    ),
    (
        Key::ServiceRecoveryFileFailed,
        "não foi possível ler, gravar ou remover “{name}” ({reason})",
    ),
    (
        Key::ServiceRecoveryFileHeld,
        "“{name}” está aberto em outro programa; feche-o lá e tente de novo",
    ),
    (
        Key::ServiceRecoveryFileGone,
        "“{name}” não está mais lá; verifique a pasta de novo",
    ),
    (
        Key::ServiceRecoveryNoRoomFor,
        "não há mais espaço em disco para “{name}”; libere espaço e tente de novo",
    ),
    (
        Key::ServiceRecoveryAnotherProgram,
        "Outro programa está com este arquivo aberto.",
    ),
    (
        Key::ServiceRecoveryFolderGone,
        "a pasta de gravações que você escolheu não foi encontrada; conecte a unidade \
         e verifique de novo",
    ),
    (
        Key::ServiceRecoveryIsWhole,
        "está completa, mas não foi encerrada corretamente",
    ),
    (Key::ServiceRecoveryIsPart, "parte dela pode ser recuperada"),
    (
        Key::ServiceRecoveryIsLost,
        "nada pode ser recuperado: {reason}",
    ),
    (
        Key::ServiceRecoveryIsNewer,
        "foi gravada por uma versão mais recente do Open Record (versão {version} do \
         diário)",
    ),
    (
        Key::ServiceRecoveryDamaged,
        "O fragmento {fragment} está danificado ({reason}); ele e tudo o que vem \
         depois, {size}, não podem ser usados.",
    ),
    (
        Key::ServiceRecoveryBlank,
        "O arquivo tem um espaço em branco onde o próximo fragmento deveria começar; \
         os últimos {size} não podem ser usados.",
    ),
    (
        Key::ServiceRecoveryTrackSkips,
        "A faixa {track} pula {duration} no fragmento {fragment}.",
    ),
    (
        Key::ServiceRecoveryTrackGoesBack,
        "A faixa {track} volta {duration} no fragmento {fragment}.",
    ),
    (
        Key::ServiceRecoveryMoreJumps,
        "A linha do tempo pula mais {count} vezes.",
    ),
    (
        Key::ServiceRecoveryBoxSize,
        "um bloco tem um tamanho impossível",
    ),
    (
        Key::ServiceRecoveryUnexpectedBox,
        "contém um bloco que não deveria estar ali",
    ),
    (
        Key::ServiceRecoveryHeaderTooLarge,
        "o cabeçalho é muito maior do que o de qualquer gravação",
    ),
    (
        Key::ServiceRecoveryOutOfSequence,
        "o número não segue o do fragmento anterior",
    ),
    (
        Key::ServiceRecoveryUnknownTrack,
        "indica uma faixa que o arquivo não declara",
    ),
    (
        Key::ServiceRecoveryMalformedHeader,
        "o cabeçalho está malformado",
    ),
    (
        Key::ServiceRecoveryDataLayout,
        "os dados não correspondem ao cabeçalho",
    ),
    (
        Key::ServiceRecoveryChecksum,
        "o conteúdo não corresponde à soma de verificação registrada no diário",
    ),
    (
        Key::ServiceTheGraphicsDeviceWasResetThe,
        "O dispositivo gráfico foi reiniciado; a captura está sendo reaberta.",
    ),
    (
        Key::ServiceThePreviewCouldNotStart,
        "Não foi possível iniciar a prévia.",
    ),
    (
        Key::ServiceThePreviewCouldNotBeDrawn,
        "Não foi possível desenhar a prévia.",
    ),
    (
        Key::ServiceTheSceneCouldNotBeLaid,
        "Não foi possível montar a cena.",
    ),
    (
        Key::ServiceTheTransitionCouldNotBeDrawn,
        "Não foi possível desenhar a transição.",
    ),
    (
        Key::ServiceTheFiltersCouldNotBeDrawn,
        "Não foi possível desenhar os filtros.",
    ),
    (
        Key::ServiceTheMaskImageCouldNotBe,
        "Não foi possível ler a imagem da máscara.",
    ),
    (
        Key::ServiceThisSourceHasNotSentA,
        "Esta fonte ainda não enviou nenhuma imagem.",
    ),
    (
        Key::ServiceChooseACameraOrCaptureCard,
        "Escolha uma câmera ou placa de captura.",
    ),
    (
        Key::ServiceChooseAnImageFile,
        "Escolha um arquivo de imagem.",
    ),
    (Key::ServiceChooseADisplay, "Escolha um monitor."),
    (Key::ServiceChooseAWindow, "Escolha uma janela."),
    (
        Key::ServiceTextIsNotDrawnYet,
        "O texto ainda não é desenhado.",
    ),
    (
        Key::ServiceTheChatWidgetIsNotDrawn,
        "O widget de chat ainda não é desenhado na tela.",
    ),
    (
        Key::ServiceTheAlertWidgetIsNotDrawn,
        "O widget de alertas ainda não é desenhado na tela.",
    ),
    (
        Key::ServiceTheSourceStoppedBeforeItWas,
        "A fonte parou antes de ficar pronta.",
    ),
    (
        Key::ServiceTheCaptureDeliveredFramesThePreview,
        "A captura forneceu quadros que a prévia não consegue desenhar.",
    ),
    (
        Key::ServiceTheSourceCouldNotBeOpened,
        "Não foi possível abrir a fonte.",
    ),
    (
        Key::ServiceTheDisplaysCouldNotBeListed,
        "Não foi possível listar os monitores.",
    ),
    (
        Key::ServiceThisDisplayIsNotConnected,
        "Este monitor não está conectado.",
    ),
    (
        Key::ServiceTheDisplayCouldNotBeCaptured,
        "Não foi possível capturar o monitor.",
    ),
    (Key::ServicePortalChooseAScreen, "Escolher um monitor…"),
    (Key::ServicePortalChooseAWindow, "Escolher uma janela…"),
    (Key::ServiceChosenScreen, "Monitor escolhido {count}"),
    (Key::ServiceChosenWindow, "Janela escolhida {count}"),
    (
        Key::ServiceNoDesktopSession,
        "Não é possível capturar o monitor: o Open Record não está rodando em uma \
         sessão de área de trabalho.",
    ),
    (
        Key::ServiceNoCapturePortal,
        "Não é possível capturar o monitor: esta área de trabalho Wayland não tem um \
         portal de captura de tela. Instale o xdg-desktop-portal e o portal feito para \
         esta área de trabalho.",
    ),
    (
        Key::ServiceNoPipeWire,
        "Não é possível capturar o monitor: o PipeWire não está instalado.",
    ),
    (
        Key::ServiceNoXServer,
        "Não é possível capturar o monitor: o servidor X não responde.",
    ),
    (
        Key::ServiceXDesktopColours,
        "Não é possível capturar o monitor: esta área de trabalho X11 não usa cores de \
         24 bits.",
    ),
    (
        Key::ServiceMacosKeepsFromRecordingTheScreen,
        "O Open Record ainda não tem permissão para gravar a tela do computador. \
         Permita em Ajustes do Sistema, Privacidade e Segurança, e abra-o de novo.",
    ),
    (
        Key::ServiceTheSystemDoesNotAllowDisplays,
        "O sistema não permite capturar monitores.",
    ),
    (
        Key::ServiceTheDisplayIsNoLongerAvailable,
        "O monitor não está mais disponível.",
    ),
    (
        Key::ServiceTheWindowsCouldNotBeListed,
        "Não foi possível listar as janelas.",
    ),
    (
        Key::ServiceThisWindowIsNotOpen,
        "Esta janela não está aberta.",
    ),
    (
        Key::ServiceTheWindowCouldNotBeCaptured,
        "Não foi possível capturar a janela.",
    ),
    (
        Key::ServiceTheSystemDoesNotAllowWindows,
        "O sistema não permite capturar janelas.",
    ),
    (
        Key::ServiceThisVersionOfWindowsDoesNot,
        "Este sistema não permite capturar esta janela.",
    ),
    (Key::ServiceTheWindowWasClosed, "A janela foi fechada."),
    (
        Key::ServiceThisBuildCannotCapturePartOf,
        "Esta versão não consegue capturar parte de um monitor.",
    ),
    (
        Key::ServiceTheChosenPartDoesNotFit,
        "A parte escolhida não cabe no monitor.",
    ),
    (
        Key::ServiceWaitingForTheFirstFrame,
        "Aguardando o primeiro quadro.",
    ),
    (
        Key::ServiceSkewedItemsAreNotDrawnYet,
        "Itens inclinados ainda não são desenhados.",
    ),
    (
        Key::ServiceItemsCutByANestedScene,
        "Itens cortados pelas bordas de uma cena aninhada ainda não são desenhados.",
    ),
    (
        Key::ServiceThePictureOfTheDisplayCould,
        "Não foi possível mostrar a imagem do monitor.",
    ),
    (
        Key::ServiceTheDisplaysCouldNotBePlaced,
        "Não foi possível posicionar os monitores.",
    ),
    (
        Key::ServiceNoPictureOfTheDisplayCould,
        "Não foi possível obter uma imagem do monitor.",
    ),
    (
        Key::ServiceTheDisplayIsNotConnected,
        "O monitor não está conectado.",
    ),
    (
        Key::ServiceScreenCaptureIsNotAllowedFor,
        "O Open Record não tem permissão para capturar a tela do computador.",
    ),
    (
        Key::ServiceTheSlideshowFolderCouldNotBe,
        "Não foi possível abrir a pasta da apresentação de slides.",
    ),
    (
        Key::ServiceChooseTheSlideshowFolderNotA,
        "Escolha a pasta da apresentação de slides, não um arquivo.",
    ),
    (
        Key::ServiceTheSlideshowFolderCouldNotBeRead,
        "Não foi possível ler a pasta da apresentação de slides.",
    ),
    (
        Key::ServiceTheSlideshowFolderHoldsNoPng,
        "A pasta da apresentação de slides não tem nenhuma imagem PNG, JPEG, BMP, GIF \
         ou WebP.",
    ),
    (
        Key::ServiceTheSlideshowFolderHoldsImagesAt,
        "A pasta da apresentação de slides tem {count} imagens; no máximo {most} são \
         exibidas.",
    ),
    (
        Key::ServiceTheImageIsTooLargeAt,
        "A imagem é grande demais: no máximo {side} pixels por lado e {area} \
         megapixels.",
    ),
    (
        Key::ServiceTheImageFileCouldNotBe,
        "Não foi possível abrir o arquivo de imagem.",
    ),
    (
        Key::ServiceChooseAFileNotAFolder,
        "Escolha um arquivo, não uma pasta.",
    ),
    (
        Key::ServiceTheImageFileIsLargerThan,
        "O arquivo de imagem tem mais de {size} MiB.",
    ),
    (
        Key::ServiceChooseAPngJpegBmpGif,
        "Escolha uma imagem PNG, JPEG, BMP, GIF ou WebP.",
    ),
    (Key::ServiceTheImageIsTooLarge, "A imagem é grande demais."),
    (
        Key::ServiceTheImageFileCouldNotBeRead,
        "Não foi possível ler o arquivo de imagem.",
    ),
    (
        Key::ServiceTheImageFileIsDamagedOr,
        "O arquivo de imagem está danificado ou não é uma imagem.",
    ),
    (
        Key::ServiceTheVideoFileIsMissing,
        "O arquivo de vídeo não foi encontrado.",
    ),
    (
        Key::ServiceThisIsAFolderNotA,
        "Isto é uma pasta, não um arquivo de vídeo.",
    ),
    (
        Key::ServiceTheVideoCouldNotBeOpened,
        "Não foi possível abrir o vídeo.",
    ),
    (
        Key::ServiceMediaFoundationIsNotAvailableOn,
        "O Media Foundation não está disponível neste sistema.",
    ),
    (
        Key::ServiceTheVideoFileCannotBeRead,
        "Não é possível ler o arquivo de vídeo: acesso negado.",
    ),
    (
        Key::ServiceTheVideoFileIsInUse,
        "O arquivo de vídeo está sendo usado por outro programa.",
    ),
    (
        Key::ServiceWindowsCannotReadThisKindOf,
        "Este sistema não consegue ler esse tipo de arquivo.",
    ),
    (
        Key::ServiceThisComputerCannotReadThisKindOf,
        "Este computador não consegue ler esse tipo de arquivo.",
    ),
    (
        Key::ServiceTheVideoFileCouldNotBe,
        "Não foi possível abrir o arquivo de vídeo.",
    ),
    (
        Key::ServiceWindowsHasNoDecoderForThis,
        "Este sistema não tem decodificador para o formato deste vídeo ({name}).",
    ),
    (
        Key::ServiceThisComputerHasNoDecoderForThis,
        "Este computador não tem decodificador para o formato deste vídeo ({name}).",
    ),
    (
        Key::ServiceWindowsHasNoDecoderForThisVideo,
        "Este sistema não tem decodificador para o formato deste vídeo.",
    ),
    (
        Key::ServiceThisComputerHasNoDecoderForThisVideo,
        "Este computador não tem decodificador para o formato deste vídeo.",
    ),
    (
        Key::ServiceThisFileHasNoVideo,
        "Este arquivo não tem vídeo.",
    ),
    (
        Key::ServiceTheVideoFileCouldNotBeRead,
        "Não foi possível ler o arquivo de vídeo.",
    ),
    (
        Key::ServiceTheVideoFileCannotBeReadFrom,
        "Não é possível ler o arquivo de vídeo a partir desse local.",
    ),
    (
        Key::ServiceAPictureOfTheVideoCould,
        "Não foi possível ler uma imagem do vídeo.",
    ),
    (
        Key::ServiceThatDisplayIsNotConnected,
        "Esse monitor não está conectado.",
    ),
    (
        Key::ServiceThatCanvasNoLongerExists,
        "Essa tela não existe mais.",
    ),
    (
        Key::ServiceThatCanvasIsTurnedOff,
        "Essa tela está desativada.",
    ),
    (
        Key::ServiceThatSceneNoLongerExists,
        "Essa cena não existe mais.",
    ),
    (
        Key::ServiceStudioModeIsOff,
        "o modo estúdio está desativado",
    ),
    (
        Key::ServiceInStudioModeTheProgramChanges,
        "no modo estúdio, o Programa só muda por meio de uma transição",
    ),
    (Key::ServiceSceneDoesNotExist, "a cena {id} não existe"),
    (
        Key::ServiceTheRequestedSizeIsEmpty,
        "O tamanho pedido está vazio.",
    ),
    (
        Key::ServiceTheRequestedFrameRateIsNot,
        "A taxa de quadros pedida não é válida.",
    ),
    (
        Key::ServiceTheDeviceListsNoVideoModes,
        "O dispositivo não informa nenhum modo de vídeo.",
    ),
    (
        Key::ServiceTheDeviceOnlyOffersFormatsOpen,
        "O dispositivo só oferece formatos que o Open Record não consegue ler.",
    ),
    (
        Key::ServiceTheDeviceDoesNotOfferThe,
        "O dispositivo não oferece o formato {format}.",
    ),
    (
        Key::ServiceTheDeviceDoesNotOffer,
        "O dispositivo não oferece {size}.",
    ),
    (
        Key::ServiceTheDeviceOffersNoModeAt,
        "O dispositivo não oferece nenhum modo a {rate} quadros por segundo que atenda \
         ao pedido.",
    ),
    (Key::ServiceEnterAName, "Digite um nome."),
    (
        Key::ServiceUseAtMost64Characters,
        "Use no máximo 64 caracteres.",
    ),
    (
        Key::ServiceRemoveControlCharacters,
        "Remova os caracteres de controle.",
    ),
    (
        Key::ServiceWindowsDidNotGetPermissionSo,
        "O Windows não recebeu permissão, então nada mudou.",
    ),
    (
        Key::ServiceThisBuildOfOpenRecordHas,
        "Esta versão do Open Record não tem o componente de câmera.",
    ),
    (
        Key::ServiceAnAppIsUsingTheCamera,
        "Um aplicativo está usando a câmera. Feche os aplicativos de câmera e tente de \
         novo.",
    ),
    (
        Key::ServiceCouldNotSaveTheName,
        "Não foi possível salvar o nome: {error}",
    ),
    (Key::ServiceVirtualCamera, "câmera virtual: {reason}"),
    (
        Key::ServiceVirtualCameraFeed,
        "imagem da câmera virtual: {reason}",
    ),
    (
        Key::ServiceTheProgramStoppedSendingPicturesTo,
        "O programa parou de enviar imagens para a câmera.",
    ),
    (
        Key::ServiceTheCameraAskedForAPicture,
        "A câmera pediu uma imagem sem tamanho nem taxa de quadros.",
    ),
    (
        Key::ServiceTheProgramHasNoPictureFor,
        "O programa não tem imagem para a câmera.",
    ),
    (
        Key::ServiceCannotStoreTheAudioRouting,
        "não foi possível salvar o roteamento de áudio: {error}",
    ),
    (
        Key::ServiceTheAudioEngineRefusedTheRouting,
        "o motor de áudio recusou o roteamento: {error}",
    ),
    (Key::ServiceDoesNotExist, "{node} não existe"),
    (
        Key::ServiceAtMostPresetsAreAllowed,
        "são permitidas no máximo {max} predefinições",
    ),
    (
        Key::ServiceInvalidPresetName,
        "nome de predefinição inválido",
    ),
    (
        Key::ServiceCannotReadThePreset,
        "não foi possível ler a predefinição: {error}",
    ),
    (
        Key::ServiceThePresetIsNotAValid,
        "a predefinição não é um roteamento válido ({count} problemas)",
    ),
    (
        Key::ServiceTheEffectPresetHasNoEffect,
        "a predefinição de efeitos não tem nenhum efeito, tem efeitos demais ou tem um \
         valor fora do limite",
    ),
    (
        Key::ServiceAChainHoldsAtMostEffects,
        "uma cadeia tem no máximo {max} efeitos",
    ),
    (
        Key::ServiceThereIsNoEffectTheChain,
        "não existe o efeito {number} (a cadeia tem {count})",
    ),
    (
        Key::ServiceAtMostNodesMayCarryEffects,
        "no máximo {max} nós podem ter efeitos",
    ),
    (
        Key::ServiceCannotBeMonitored,
        "não é possível monitorar {name}: {reason}",
    ),
    (Key::ServiceThereIsNothingToPaste, "não há nada para colar"),
    (
        Key::ServiceANodeCannotFeedItself,
        "um nó não pode alimentar a si mesmo",
    ),
    (
        Key::ServiceAnInputDoesNotReceiveSignal,
        "uma entrada não recebe sinal",
    ),
    (
        Key::ServiceAlreadyJoinsTheseNodes,
        "{link} já liga estes nós; duplique essa ligação para ler a fonte em outro \
         ponto",
    ),
    (
        Key::ServiceAlreadyReadsThatPoint,
        "{link} já lê a fonte nesse ponto",
    ),
    (
        Key::ServiceEveryPointIsRead,
        "as ligações entre estes nós já leem a fonte em todos os pontos",
    ),
    (
        Key::ServiceThisLinkWouldMakeAFeedback,
        "esta ligação criaria um loop de realimentação",
    ),
    (
        Key::ServiceARecordingTakesTracksOnly,
        "uma gravação só aceita faixas: envie este som para uma faixa primeiro",
    ),
    (
        Key::ServiceAChannelTakesATrackOrABus,
        "um canal aceita uma faixa ou um bus: envie este som para uma faixa primeiro",
    ),
    (
        Key::ServiceAChannelCannotCarryAMonitoring,
        "um canal não pode levar um bus de monitoramento nem uma saída de dispositivo",
    ),
    (
        Key::ServiceAChannelCarriesTwoAudioChannels,
        "um canal leva no máximo dois canais de áudio",
    ),
    (
        Key::ServiceTheseTwoAreAlreadyWired,
        "estes dois já estão ligados",
    ),
    (
        Key::ServiceTheseTwoAreNotWired,
        "estes dois não estão ligados",
    ),
    (
        Key::ServiceARecordingKeepsAtLeastOneTrack,
        "uma gravação mantém pelo menos uma faixa",
    ),
    (
        Key::ServiceAChannelAlwaysCarriesOneSound,
        "um canal sempre leva um som: ligue outra faixa a ele para substituir esta",
    ),
    (
        Key::ServiceAtMostChannelsCarryTheirOwn,
        "no máximo {limit} canais levam um som próprio",
    ),
    (
        Key::ServiceTheGainMustBeFromSilence,
        "o ganho deve ficar entre o silêncio e +24 dB",
    ),
    (Key::ServiceAlwaysHasAColour, "{node} sempre tem uma cor"),
    (
        Key::ServiceHasNoFaderToMute,
        "{node} não tem fader para silenciar",
    ),
    (Key::ServiceNothingIsSelected, "nada está selecionado"),
    (Key::ServiceIsNotAnAuxBus, "{bus} não é um bus Aux"),
    (Key::ServiceIsNotASend, "{link} não é um envio"),
    (
        Key::ServiceAudioDevicesAreNotSupported,
        "dispositivos de áudio não são suportados: {what}",
    ),
    (
        Key::ServiceAudioEndpointNotFound,
        "dispositivo de áudio não encontrado",
    ),
    (
        Key::ServiceSeveralAudioEndpointsShareTheRemembered,
        "vários dispositivos de áudio têm o nome memorizado",
    ),
    (
        Key::ServiceUnsupportedAudioFormat,
        "formato de áudio não suportado: {format}",
    ),
    (Key::ServiceAudioDeviceLost, "dispositivo de áudio perdido"),
    (Key::ServiceAudioEngineStopped, "o motor de áudio parou"),
    (
        Key::ServiceTheMonitorWouldFeedBack,
        "o monitoramento causaria realimentação: {reason}",
    ),
    (
        Key::ServiceThisDeviceDoesNotReportThe,
        "este dispositivo não informa os tamanhos de buffer que aceita; o padrão dele \
         será usado",
    ),
    (
        Key::ServiceThisDeviceReportsBufferSizesThat,
        "este dispositivo informa tamanhos de buffer que não podem ser usados",
    ),
    (
        Key::ServiceThisInputIsNoLongerIn,
        "esta entrada não está mais no roteamento de áudio",
    ),
    (
        Key::ServiceSafeModeTheSavedAudioRouting,
        "Modo de segurança: o roteamento de áudio salvo não é aberto nesta sessão.",
    ),
    (
        Key::ServiceTheAudioRoutingCouldNotBe,
        "Não foi possível carregar ou salvar o roteamento de áudio: consulte o log.",
    ),
    (
        Key::ServiceTheLowestStreamBitrateMustBe,
        "A menor taxa de bits da transmissão deve ficar entre 25 e 100%.",
    ),
    (
        Key::ServiceTheSignInConfigurationIsInvalid,
        "a configuração de login é inválida: {what}",
    ),
    (
        Key::ServiceTheSignInListenerCouldNot,
        "não foi possível abrir a escuta local do login na interface de loopback",
    ),
    (Key::ServiceTheSignInTimedOut, "o tempo do login se esgotou"),
    (Key::ServiceTheSignInWasCancelled, "o login foi cancelado"),
    (
        Key::ServiceTheSignInReplyCouldNot,
        "não foi possível verificar a resposta do login",
    ),
    (
        Key::ServiceTheSignInReplyCarriedNo,
        "a resposta do login não trouxe o código de autorização",
    ),
    (
        Key::ServiceThePlatformRefusedTheSignIn,
        "a plataforma recusou o login ({code})",
    ),
    (
        Key::ServiceThePlatformRefusedTheRequest,
        "a plataforma recusou o pedido ({code})",
    ),
    (
        Key::ServiceThePlatformAnsweredWithHttpStatus,
        "a plataforma respondeu com o status HTTP {status}",
    ),
    (
        Key::ServiceThePlatformAnswerCouldNotBe,
        "não foi possível ler a resposta da plataforma",
    ),
    (
        Key::ServiceThePlatformCouldNotBeReached,
        "não foi possível acessar a plataforma",
    ),
    (
        Key::ServiceSigningInToThisPlatformIs,
        "o login nesta plataforma não está disponível no momento; tente de novo mais tarde",
    ),
    (
        Key::ServiceNoAccountIsLinkedToThis,
        "nenhuma conta está vinculada a este destino",
    ),
    (
        Key::ServiceTheSignInHasExpiredOr,
        "o login expirou ou foi revogado; entre de novo",
    ),
    (
        Key::ServiceThePlatformGaveNoWayTo,
        "a plataforma não ofereceu uma forma de renovar este login; ele vale até \
         expirar",
    ),
    (
        Key::ServiceSecureCredentialStorageFailed,
        "o armazenamento seguro de credenciais falhou",
    ),
    (
        Key::ServiceNoSecretService,
        "o armazenamento seguro de credenciais está indisponível: nenhum Secret \
         Service, como GNOME Keyring ou KWallet, responde nesta sessão",
    ),
    (
        Key::ServiceTheSystemRandomSourceFailed,
        "a fonte de números aleatórios do sistema falhou",
    ),
    (
        Key::ServiceARecordingIsRunningStopIt,
        "há uma gravação em andamento. Pare-a e depois atualize",
    ),
    (
        Key::ServiceAStreamIsRunningEndIt,
        "há uma transmissão em andamento. Encerre-a e depois atualize",
    ),
    (
        Key::ServiceCannotListTheReleasesOnGithub,
        "não foi possível listar as versões no GitHub: {reason}",
    ),
    (
        Key::ServiceCannotStartTheInstaller,
        "não foi possível iniciar o instalador: {reason}",
    ),
    (
        Key::ServiceThePackageIsNotSignedBy,
        "O pacote não está assinado por uma chave confiável.",
    ),
    (
        Key::ServiceThePackageIsDamagedOrWas,
        "O pacote está danificado ou foi alterado.",
    ),
    (
        Key::ServiceThePackageIsNotAValid,
        "O pacote não é um plugin válido do Open Record.",
    ),
    (
        Key::ServiceThisPluginNeedsADifferentVersion,
        "Este plugin precisa de outra versão do Open Record.",
    ),
    (
        Key::ServiceThisPluginDoesNotRunOn,
        "Este plugin não funciona neste sistema.",
    ),
    (
        Key::ServiceThePluginNeedsPermissionsThatWere,
        "O plugin precisa de permissões que não foram concedidas.",
    ),
    (
        Key::ServiceNoSuchPluginIsInstalled,
        "Esse plugin não está instalado.",
    ),
    (
        Key::ServicePluginsCouldNotBeReadOr,
        "Não foi possível ler ou gravar os plugins.",
    ),
    (
        Key::ServiceTooLittleFreeSpaceToRecord,
        "Pouco espaço livre para gravar: libere espaço, escolha outra pasta ou reduza \
         o limite de parada nas configurações.",
    ),
    (
        Key::ServiceDiskSpaceIsLowTheRecording,
        "Pouco espaço em disco: a gravação para antes de o disco encher.",
    ),
    (
        Key::ServiceFreeSpaceFellUnderTheStopLevelSo,
        "O espaço livre caiu abaixo do limite de parada, então a gravação parou; o \
         arquivo foi mantido.",
    ),
    (
        Key::ServiceNoMobileCanvasIsOnTurn,
        "Nenhuma tela Mobile está ativada: ative uma em Configurações > Vídeo ou grave \
         outra tela.",
    ),
    (
        Key::ServiceNoPcCanvasIsOnTurn,
        "Nenhuma tela PC está ativada: ative uma em Configurações > Vídeo ou grave \
         outra tela.",
    ),
    (
        Key::ServiceDoesNotTakeSoundChooseMp4,
        "{container} não aceita som {codec}: escolha {formats}, outro codec em \
         Configurações > Áudio ou nenhuma faixa.",
    ),
    (Key::ServiceMp4OrMkv, "MP4 ou MKV"),
    (Key::ServiceMp4MkvOrWebm, "MP4, MKV ou WebM"),
    (
        Key::ServiceThereIsNotEnoughFreeSpace,
        "Não há espaço livre suficiente para a reserva de emergência.",
    ),
    (
        Key::ServiceTheEmergencyReserveCouldNotBe,
        "Não foi possível gravar ou remover a reserva de emergência.",
    ),
    (
        Key::ServiceChoosingAFolderForTheDelay,
        "Escolher uma pasta para o atraso não está disponível nesta versão.",
    ),
    (
        Key::ServiceThisPermissionCannotBeAskedFor,
        "Não é possível pedir esta permissão aqui.",
    ),
    (
        Key::ServiceThePermissionRequestFailed,
        "O pedido de permissão falhou.",
    ),
    (
        Key::ServiceTooManyAlertsAreWaitingTo,
        "Há alertas demais esperando para aparecer.",
    ),
    (
        Key::ServiceThisAlertWidgetIsNotIn,
        "Este widget de alertas não está nas cenas.",
    ),
    (
        Key::ServiceTheCouldNotBeListed,
        "Não foi possível carregar a lista ({what}).",
    ),
    (
        Key::ServiceTheChatWidgetCouldNotBe,
        "Não foi possível desenhar o widget de chat.",
    ),
    (
        Key::ServiceThisBuildCannotCaptureCamerasOr,
        "Esta versão não consegue capturar câmeras nem placas de captura.",
    ),
    (
        Key::ServiceAddVideosToThePlaylist,
        "Adicione vídeos à playlist.",
    ),
    (
        Key::ServiceVideoFilesAreNotPlayedIn,
        "Arquivos de vídeo não são reproduzidos nesta versão.",
    ),
    (
        Key::ServiceThePlaylistCouldNotBeOpened,
        "Não foi possível abrir a playlist.",
    ),
    (
        Key::ServiceThisVideoHasNoPicture,
        "Este vídeo não tem imagem.",
    ),
    (
        Key::ServiceThisVideoIsLargerThan3840,
        "Este vídeo é maior que 3840 × 2160.",
    ),
    (
        Key::ServiceConnectingToTheAddress,
        "Conectando ao endereço.",
    ),
    (
        Key::ServiceTheAddressCouldNotBeOpened,
        "Não foi possível abrir o endereço.",
    ),
    (Key::ServiceTheStreamEnded, "A transmissão terminou."),
    (
        Key::ServiceTypeTheAddressOfTheStream,
        "Digite o endereço da transmissão.",
    ),
    (
        Key::ServiceNetworkStreamsAreNotPlayedIn,
        "Transmissões de rede não são reproduzidas nesta versão.",
    ),
    (
        Key::ServiceWindowsCannotReadWhatThis,
        "Este sistema não consegue ler o que este endereço envia.",
    ),
    (
        Key::ServiceThisComputerCannotReadWhatThisAddress,
        "Este computador não consegue ler o que este endereço envia.",
    ),
    (
        Key::ServiceChooseTheSlideshowImages,
        "Escolha as imagens da apresentação de slides.",
    ),
    (
        Key::ServiceSlideshowFoldersAreNotReadIn,
        "Pastas de apresentação de slides não são lidas nesta versão.",
    ),
    (
        Key::ServiceTheSlideshowFolderHoldsNoImage,
        "A pasta da apresentação de slides não tem nenhuma imagem.",
    ),
    (
        Key::ServiceTheImageCouldNotBeDecoded,
        "Não foi possível decodificar a imagem.",
    ),
    (
        Key::ServiceTheImageWasNotDecodedInto,
        "A imagem não foi carregada na memória.",
    ),
    (
        Key::ServiceTheImageWasDecodedIntoA,
        "A imagem foi decodificada em um formato que as apresentações de slides não \
         conseguem exibir.",
    ),
    (
        Key::ServiceTheDecodedImageIsIncomplete,
        "A imagem decodificada está incompleta.",
    ),
    (Key::ServiceTheImageIsEmpty, "A imagem está vazia."),
    (Key::ServiceChooseAVideoFile, "Escolha um arquivo de vídeo."),
    (
        Key::ServiceTheCameraOrCaptureCardIs,
        "A câmera ou placa de captura não está conectada.",
    ),
    (
        Key::ServiceAnotherApplicationIsUsingTheCamera,
        "Outro aplicativo está usando a câmera ou placa de captura.",
    ),
    (
        Key::ServiceCameraAccessIsTurnedOffIn,
        "O acesso à câmera está desativado nas configurações de privacidade do sistema.",
    ),
    (
        Key::ServiceTheDeviceOffersNoFormatThe,
        "O dispositivo não oferece nenhum formato que a fonte possa usar.",
    ),
    (
        Key::ServiceTheDeviceCouldNotBeOpened,
        "Não foi possível abrir o dispositivo depois de várias tentativas.",
    ),
    (
        Key::ServiceTheCameraOrCaptureCardStopped,
        "A câmera ou placa de captura parou; ela está sendo reaberta.",
    ),
    (
        Key::ServiceTheCameraOrCaptureCardCould,
        "Não foi possível abrir a câmera ou placa de captura.",
    ),
    (
        Key::ServiceTheStingerFolderCouldNotBe,
        "Não foi possível abrir a pasta do stinger.",
    ),
    (
        Key::ServiceChooseTheFolderOfTheStinger,
        "Escolha a pasta com os quadros do stinger, não um arquivo.",
    ),
    (
        Key::ServiceTheStingerFolderCouldNotBeRead,
        "Não foi possível ler a pasta do stinger.",
    ),
    (
        Key::ServiceTheStingerFolderHoldsNoPng,
        "A pasta do stinger não tem nenhum quadro PNG, JPEG, BMP, GIF ou WebP.",
    ),
    (
        Key::ServiceTheStingerHasFramesAtMost,
        "O stinger tem {count} quadros; no máximo {most} são reproduzidos.",
    ),
    (
        Key::ServiceStingerFrameIsXPixelsAnd,
        "O quadro {number} do stinger tem {width} x {height} pixels e o primeiro tem \
         {first}: todos os quadros devem ter o mesmo tamanho.",
    ),
    (
        Key::ServiceTheStingerFramesOfPixelsWould,
        "Os {count} quadros do stinger, de {size} pixels, ocupariam {memory} MiB de \
         memória; o máximo é {most} MiB.",
    ),
    (
        Key::ServiceChooseTheFolderOfTheStingerFrames,
        "escolha a pasta com os quadros do stinger",
    ),
    (
        Key::ServiceThisOperatingSystemHasNoSupported,
        "Este sistema operacional não tem uma câmera virtual suportada.",
    ),
    (
        Key::ServiceOnLinuxTheCameraIsA,
        "No Linux, a câmera é um dispositivo v4l2loopback, carregado fora do Open \
         Record.",
    ),
    (
        Key::ServiceV4l2loopbackIsNotLoaded,
        "O módulo v4l2loopback não está carregado. Instale o v4l2loopback e carregue-o \
         com: sudo modprobe v4l2loopback exclusive_caps=1 card_label=\"Open Record\"",
    ),
    (
        Key::ServiceV4l2loopbackHasNoDevice,
        "O módulo v4l2loopback está carregado, mas não tem nenhum dispositivo. \
         Descarregue-o com: sudo modprobe -r v4l2loopback, depois carregue-o com: sudo \
         modprobe v4l2loopback exclusive_caps=1 card_label=\"Open Record\"",
    ),
    (
        Key::ServiceThisAccountMayNotWriteTo,
        "esta conta não tem permissão para gravar em {name}: o administrador deste \
         computador pode liberar",
    ),
    (
        Key::ServiceMacosTakesASignedCamera,
        "O Open Record não tem câmera virtual no macOS: o macOS só aceita uma de \
         aplicativos assinados com uma conta paga de desenvolvedor da Apple, que o \
         Open Record não tem.",
    ),
    (
        Key::ServiceTheVirtualCameraNeedsWindows11,
        "A câmera virtual precisa do Windows 11, compilação 22000 ou posterior.",
    ),
    (
        Key::ServiceTheCameraIsNotInstalledYet,
        "A câmera ainda não está instalada.",
    ),
    (
        Key::ServiceTheCameraComponentIsMissingInstall,
        "O componente de câmera não foi encontrado. Instale-o de novo.",
    ),
    (
        Key::ServiceThisWindowsAccountIsNotSet,
        "Esta conta do Windows ainda não está configurada para a câmera.",
    ),
    (
        Key::ServiceThisWindowsAccountCannotBeIdentified,
        "Não é possível identificar esta conta do Windows.",
    ),
    (
        Key::ServiceMediaFoundationVirtualCamerasAreNot,
        "As câmeras virtuais do Media Foundation não estão disponíveis nesta edição do \
         Windows ({detail}). As edições N do Windows precisam do Media Feature Pack.",
    ),
    (
        Key::ServiceWindowsDeniedCameraAccessTurnOn,
        "O Windows negou o acesso à câmera. Ative “Permitir que aplicativos da área de \
         trabalho acessem a câmera” em Configurações > Privacidade e segurança > \
         Câmera.",
    ),
    (
        Key::ServiceTheVirtualCameraNeeds64Bit,
        "A câmera virtual precisa do Windows 11 de 64 bits.",
    ),
    (
        Key::ServiceOpenRecordCouldNotAskWindows,
        "O Open Record não conseguiu pedir permissão ao Windows.",
    ),
    (
        Key::ServiceTheCameraComponentOfThisBuild,
        "O componente de câmera desta versão não funciona neste PC.",
    ),
    (
        Key::ServiceThisWindowsAccountCannotBeGiven,
        "Esta conta do Windows não pode receber a câmera.",
    ),
    (
        Key::ServiceTheListeningDeviceDidNotStart,
        "O dispositivo de escuta não iniciou.",
    ),
    (
        Key::ServiceNoListeningDeviceWasFound,
        "Nenhum dispositivo de escuta foi encontrado.",
    ),
    (
        Key::ServiceTheListeningDeviceCouldNotBeOpened,
        "Não foi possível abrir o dispositivo de escuta.",
    ),
    (
        Key::ServiceTheSoundOfThisVideoStopped,
        "O som deste vídeo parou.",
    ),
    (
        Key::ServiceOpenRecordCannotPlaySoundOn,
        "O Open Record ainda não consegue reproduzir som neste sistema.",
    ),
    (
        Key::ServiceAPictureOfThisVideoCould,
        "Não foi possível ler uma imagem deste vídeo.",
    ),
    (
        Key::ServiceThisPictureCouldNotBeRead,
        "Não foi possível ler esta imagem.",
    ),
    (
        Key::ServiceOpenRecordCannotPlayVideosOn,
        "O Open Record ainda não consegue reproduzir vídeos neste sistema.",
    ),
    (
        Key::ServiceClipsNeedMobile,
        "Para fazer clipes da tela Mobile, ative-a em Configurações > Vídeo.",
    ),
    (
        Key::ServiceClipOneCanvas,
        "Somente uma das duas telas foi salva. {reason}",
    ),
    (
        Key::ServiceClipsNoDisk,
        "Não é possível guardar os clipes em disco aqui: eles ficam na memória.",
    ),
    (
        Key::ServiceClipsDiskFailed,
        "Não foi possível criar o arquivo dos clipes: eles ficam na memória.",
    ),
    (
        Key::ServiceClipsDiskFull,
        "O disco está cheio: os clipes ficam na memória.",
    ),
    (
        Key::ServiceClipsNoFolder,
        "A pasta do Atraso instantâneo não pode ser usada: os clipes ficam na memória. \
         Escolha outra na página Atraso instantâneo das configurações.",
    ),
    (
        Key::ServiceClipsNeedGbOnDisk,
        "Os clipes precisam de {needed} GB em disco e há {available} GB livres: eles \
         ficam na memória.",
    ),
    (
        Key::ServiceClipsNeedAnEncoder,
        "Clipes sem gravação precisam de um codificador H.264 na placa de vídeo.",
    ),
    (
        Key::ServiceClipsCouldNotStart,
        "Não foi possível iniciar os clipes.",
    ),
    (
        Key::ServiceTheStoreCopyHasNoCamera,
        "A versão da Microsoft Store não tem câmera virtual: o Windows só aceita uma que venha de um instalador. A versão de openrecord.studio tem.",
    ),
];
