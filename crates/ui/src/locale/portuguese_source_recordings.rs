//! The Portuguese texts of `english_source_recordings.rs`.

use super::Key;

/// The keys of the recordings of sources with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::SourceRecTitle, "Gravações de fontes"),
    (
        Key::SourceRecHelp,
        "Cada uma grava uma fonte, um grupo, uma cena ou uma tela em um arquivo \
         próprio, além da gravação principal.",
    ),
    (
        Key::SourceRecNone,
        "Nenhuma ainda. Adicione uma para gravar uma fonte separadamente.",
    ),
    (
        Key::SourceRecNothingToRecord,
        "Adicione uma fonte a uma cena primeiro.",
    ),
    (Key::SourceRecAdd, "Adicionar uma gravação"),
    (Key::SourceRecStartAll, "Iniciar todas"),
    (Key::SourceRecStopAll, "Parar todas"),
    (Key::SourceRecStart, "Iniciar"),
    (Key::SourceRecStartName, "Iniciar {name}"),
    (Key::SourceRecStop, "Parar"),
    (Key::SourceRecStopName, "Parar {name}"),
    (Key::SourceRecEdit, "Configurações"),
    (Key::SourceRecEditName, "Configurações de {name}"),
    (Key::SourceRecRemove, "Remover"),
    (
        Key::SourceRecRemoveName,
        "Remover {name}, os arquivos ficam",
    ),
    (Key::SourceRecReady, "Pronta"),
    (Key::SourceRecStarting, "Iniciando…"),
    (Key::SourceRecRunning, "{time}, {size}"),
    (Key::SourceRecStopping, "Finalizando o arquivo…"),
    (Key::SourceRecLast, "Último arquivo: {file}, {time}"),
    (Key::SourceRecName, "Nome"),
    (
        Key::SourceRecNameWrong,
        "Digite um nome de 1 a 100 caracteres.",
    ),
    (Key::SourceRecTarget, "O que ela grava"),
    (
        Key::SourceRecTargetGone,
        "O que ela gravava não está nestas cenas",
    ),
    (Key::SourceRecTargetCanvas, "Tela: {name}"),
    (Key::SourceRecTargetScene, "Cena: {name}"),
    (Key::SourceRecTargetGroup, "Grupo: {name}, de {scene}"),
    (Key::SourceRecTargetGroupUnnamed, "Um grupo de {scene}"),
    (Key::SourceRecTargetSource, "Fonte: {name}"),
    (
        Key::SourceRecTargetFiltered,
        "Fonte: {name}, com os filtros dela em {scene}",
    ),
    (
        Key::SourceRecTargetHelp,
        "Um monitor, uma janela, um jogo ou uma câmera pode ser gravado assim que for \
         fonte de uma cena, no ar ou não.",
    ),
    (Key::SourceRecSize, "Tamanho"),
    (Key::SourceRecFrameRate, "Quadros por segundo"),
    (Key::SourceRecCodec, "Codec"),
    (Key::SourceRecEncoder, "Codificador"),
    (Key::SourceRecEncoderAutomatic, "Automático"),
    (Key::SourceRecEncoderProcessor, "Processador"),
    (
        Key::SourceRecEncoderHelp,
        "O processador deixa os codificadores da placa de vídeo para as outras saídas. \
         HEVC precisa da placa de vídeo, e AV1 no processador é gravado em tamanho \
         menor.",
    ),
    (Key::SourceRecBitrate, "Taxa de bits"),
    (Key::SourceRecBitrateQuality, "Pela qualidade"),
    (Key::SourceRecBitrateMbps, "{count} Mb/s"),
    (Key::SourceRecContainer, "Formato"),
    (Key::SourceRecSound, "Som"),
    (Key::SourceRecSoundAll, "Todas as faixas"),
    (Key::SourceRecSoundNone, "Nenhum"),
    (Key::SourceRecSoundSome, "Algumas faixas"),
    (Key::SourceRecFolder, "Pasta"),
    (Key::SourceRecFolderMain, "A pasta das gravações"),
    (Key::SourceRecFolderReset, "Usar a pasta das gravações"),
    (Key::SourceRecFileName, "Nome do arquivo"),
    (
        Key::SourceRecFileNameHelp,
        "{date}, {time}, {scene} e {counter} são preenchidos quando o arquivo é criado.",
    ),
    (Key::SourceRecShortcut, "Atalho"),
    (Key::SourceRecShortcutNone, "Nenhum"),
    (Key::SourceRecShortcutSet, "Escolher as teclas"),
    (Key::SourceRecShortcutPress, "Pressione as teclas…"),
    (Key::SourceRecShortcutClear, "Sem atalho"),
    (
        Key::SourceRecKeysHeld,
        "{keys} já serve para iniciar e parar sua gravação {name}.",
    ),
    (
        Key::SourceRecShortcutHelp,
        "Serve para iniciar e parar esta gravação, mesmo com o Open Record em segundo plano quando as teclas permitem.",
    ),
    (
        Key::SourceRecWithMain,
        "Iniciar e parar com a gravação principal",
    ),
    (Key::SourceRecCancel, "Cancelar"),
    (
        Key::ServiceThisRecordingWasRemoved,
        "Esta gravação foi removida.",
    ),
    (
        Key::ServiceStopThisRecordingFirst,
        "Pare esta gravação primeiro.",
    ),
    (
        Key::ServiceThereAreAlreadyRecordingsOfSources,
        "Já existem {count} gravações de fontes.",
    ),
    (
        Key::ServiceTheseSettingsDoNotGoTogether,
        "Estas configurações não combinam entre si.",
    ),
    (
        Key::ServiceRecordingsOfSourcesNotSaved,
        "Não foi possível salvar as gravações de fontes: {reason}",
    ),
    (
        Key::ServiceOpenRecordIsClosing,
        "O Open Record está fechando.",
    ),
    (
        Key::ServiceCannotComposeASource,
        "Este computador não consegue compor a imagem de uma fonte.",
    ),
    (
        Key::ServiceWhatItRecordsIsGone,
        "O que ela grava não está mais nas cenas.",
    ),
    (
        Key::ServiceItsCanvasIsOff,
        "A tela dela está desativada ou foi removida.",
    ),
    (
        Key::ServiceNoSceneOnItsCanvas,
        "Nenhuma cena está no ar na tela dela.",
    ),
    (
        Key::ServiceCardOpenedNoEncoder,
        "A placa de vídeo não abriu um codificador para ela: pare outra saída ou use o \
         processador para codificar.",
    ),
    (
        Key::ServiceProcessorOpenedNoEncoder,
        "O codificador do processador não abriu.",
    ),
    (
        Key::ServiceNoEncoderForItsCodec,
        "Este computador não tem codificador para o codec dela: escolha outro.",
    ),
    (
        Key::ServiceAv1OnTheProcessorIsSmaller,
        "AV1 no processador é gravado em tamanho menor, a no máximo 30 quadros por \
         segundo.",
    ),
    (
        Key::ServiceOpenItsSceneCollection,
        "Abra a coleção de cenas em que ela foi configurada.",
    ),
    (
        Key::ServiceItsDiskStoppedTakingData,
        "O disco dela parou de receber dados, então ela parou para as outras \
         continuarem; o que foi gravado foi mantido.",
    ),
];
