//! The Portuguese texts of `english_scenes.rs`.

use super::Key;

/// The keys of the scenes rail with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::CollectionBusy, "Espere a última alteração terminar"),
    (Key::CollectionNameTaken, "Outra coleção já tem este nome."),
    (
        Key::CollectionDeleteOpen,
        "Abra outra coleção antes de remover esta.",
    ),
    (
        Key::CollectionUnknown,
        "Essa coleção não existe mais. A lista agora está atualizada.",
    ),
    (
        Key::CollectionNotChanged,
        "Não foi possível alterar as coleções: {reason}.",
    ),
    (Key::CollectionSection, "Coleções"),
    (Key::CollectionListingOthers, "{name} (listando as outras…)"),
    (Key::CollectionOpenHint, "Aberta"),
    (Key::CollectionNew, "Nova coleção"),
    (Key::CollectionDuplicate, "Duplicar coleção"),
    (Key::CollectionRename, "Renomear coleção…"),
    (Key::CollectionListing, "Listando as coleções"),
    (Key::CollectionAddAnother, "Adicione outra coleção primeiro"),
    (Key::CollectionRemove, "Remover coleção…"),
    (Key::CollectionImport, "Importar coleção…"),
    (Key::CollectionExport, "Exportar coleção…"),
    (Key::CollectionUnreadable, "Não pode ser aberta"),
    (
        Key::CollectionRemoveUnreadable,
        "Remover coleção ilegível {number}…",
    ),
    (
        Key::CollectionRemoveUnreadableQuestion,
        "Remover esta coleção? Ela não pode ser aberta e sai da lista. O arquivo dela \
         é guardado à parte.",
    ),
    (
        Key::CollectionRemoveOpenQuestionOne,
        "Remover a coleção “{name}” e a única cena dela? “{next}” abre no lugar. O \
         arquivo dela é guardado à parte.",
    ),
    (
        Key::CollectionRemoveOpenQuestionMany,
        "Remover a coleção “{name}” e as {count} cenas dela? “{next}” abre no lugar. O \
         arquivo dela é guardado à parte.",
    ),
    (
        Key::CollectionRemoveQuestion,
        "Remover a coleção “{name}”? O arquivo dela é guardado à parte.",
    ),
    (
        Key::CollectionNotListed,
        "Não foi possível listar as coleções: {reason}.",
    ),
    (Key::CollectionNoScenes, "Nenhuma cena para exportar"),
    (Key::CollectionNotOpened, "Coleção não aberta. {reason}"),
    (
        Key::CollectionMadeNotOpened,
        "Coleção criada, mas não aberta. {reason}",
    ),
    (
        Key::CollectionCopyNotOpened,
        "Cópia criada, mas não aberta. {reason}",
    ),
    (Key::CollectionNotRemoved, "Coleção não removida. {reason}"),
    (Key::CollectionImportPrompt, "Importar"),
    (
        Key::CollectionImportNoDialog,
        "Não foi possível importar a coleção: a janela de arquivos não abriu.",
    ),
    (
        Key::CollectionImportFailed,
        "Não foi possível importar a coleção: {reason}.",
    ),
    (
        Key::CollectionNotImported,
        "Coleção não importada. {reason}",
    ),
    (
        Key::CollectionImportedNotOpened,
        "Coleção importada, mas não aberta. {reason}",
    ),
    (Key::CollectionNameNotChanged, "Nome não alterado. {reason}"),
    (Key::CollectionButtonName, "Coleção de cenas: {name}"),
    (
        Key::ScenesImportNoDialog,
        "Não foi possível importar as cenas: a janela de arquivos não abriu.",
    ),
    (
        Key::ScenesExportNoDialog,
        "Não foi possível exportar as cenas: a janela de arquivos não abriu.",
    ),
    (
        Key::ScenesImportFailed,
        "Não foi possível importar as cenas: {reason}.",
    ),
    (
        Key::ScenesExportFailed,
        "Não foi possível exportar as cenas: {reason}.",
    ),
    (Key::ScenesImportedOne, "1 cena importada."),
    (Key::ScenesImportedMany, "{count} cenas importadas."),
    (Key::ScenesExported, "Exportado para {file}."),
    (
        Key::ScenesFilesMissing,
        "Alguns arquivos não estão neste computador. Escolha-os de novo no menu de \
         cada fonte: {names}.",
    ),
    (
        Key::ScenesFilesMissingMore,
        "Alguns arquivos não estão neste computador. Escolha-os de novo no menu de \
         cada fonte: {names} e mais {count}.",
    ),
    (
        Key::ScenesImportTarget,
        "Não encontradas aqui, escolha o que elas capturam: {names}.",
    ),
    (
        Key::ScenesImportContent,
        "Defina de novo o arquivo, endereço ou texto delas: {names}.",
    ),
    (
        Key::ScenesImportSound,
        "Os sons são configurados no mixer, então estas fontes ficaram de fora: \
         {names}.",
    ),
    (
        Key::ScenesImportUnknown,
        "O Open Record não tem esse tipo de fonte, então estas ficaram de fora: \
         {names}.",
    ),
    (
        Key::ScenesImportFilters,
        "Alguns filtros delas ficaram de fora: {names}.",
    ),
    (
        Key::ScenesImportLook,
        "Estas podem ficar com aparência diferente: {names}.",
    ),
    (Key::ScenesImportMore, "{names} e mais {count}"),
    (Key::SourceKindDisplay, "Monitor"),
    (Key::SourceKindWindow, "Janela"),
    (Key::SourceFullScreenGame, "Jogo em tela cheia"),
    (Key::SourceKindVideoDevice, "Dispositivo de vídeo"),
    (Key::SourceKindImage, "Imagem"),
    (Key::SourceKindColor, "Cor"),
    (Key::SourceKindText, "Texto"),
    (Key::SourceKindSlideshow, "Apresentação de slides"),
    (Key::SourceKindVideoFile, "Arquivo de vídeo"),
    (Key::SourceKindMediaPlaylist, "Playlist de mídia"),
    (Key::SourceKindAudioFile, "Arquivo de áudio"),
    (Key::SourceKindPlugin, "Plugin"),
    (Key::PluginSourceLoading, "Procurando plugins…"),
    (
        Key::PluginSourceNone,
        "Nenhum plugin instalado fornece imagem. Instale um em Configurações > Plugins.",
    ),
    (
        Key::PluginSourceMissing,
        "O plugin escolhido não está instalado.",
    ),
    (
        Key::PluginSourceUnreadable,
        "Não foi possível ler os plugins instalados.",
    ),
    (Key::PluginSettingNoPicture, "Remover esta imagem"),
    (
        Key::PluginPictureNotFound,
        "Esta imagem não foi encontrada ou não pode ser lida.",
    ),
    (
        Key::PluginPictureNotOne,
        "Este arquivo não é uma imagem PNG, JPEG, WebP, GIF ou BMP.",
    ),
    (
        Key::PluginPictureTooLarge,
        "Esta imagem é grande demais: 16 MB no máximo.",
    ),
    (Key::PluginSourceNotChosen, "Escolha um plugin."),
    (
        Key::PluginSourceNotInThisBuild,
        "Plugins não estão disponíveis nesta versão.",
    ),
    (
        Key::PluginSourceNotRunning,
        "Este plugin não está em execução. Ative-o em Configurações > Plugins.",
    ),
    (
        Key::PluginSourceTextNotDrawn,
        "Não foi possível desenhar o texto do plugin.",
    ),
    (Key::ScenesMissing, "Não encontrado"),
    (Key::ScenesGroup, "Grupo"),
    (Key::ScenesNestedScene, "Cena aninhada"),
    (Key::ScenesGroupEmpty, "Grupo · vazio"),
    (Key::ScenesGroupOne, "Grupo · {count} item"),
    (Key::ScenesGroupMany, "Grupo · {count} itens"),
    (Key::ScenesNotChosen, "não escolhido"),
    (Key::ScenesTextEmpty, "vazio"),
    (Key::ScenesContainsThis, "Contém esta cena"),
    (Key::ScenesTooDeep, "Ficaria aninhada demais"),
    (Key::ScenesCannotPlace, "Não pode ser colocada aqui"),
    (
        Key::ScenesRemoveScene,
        "Remover “{name}”? Você pode desfazer.",
    ),
    (
        Key::ScenesRemoveSceneHostedOne,
        "Remover “{name}”? Também sai de {count} outra cena. Você pode desfazer.",
    ),
    (
        Key::ScenesRemoveSceneHostedMany,
        "Remover “{name}”? Também sai de {count} outras cenas. Você pode desfazer.",
    ),
    (
        Key::ScenesRemoveItem,
        "Remover “{name}”? As fontes que não são usadas em outro lugar também saem. \
         Você pode desfazer.",
    ),
    (
        Key::ScenesRemoveInstanceOne,
        "Remover “{name}”? A fonte continua em {count} outro lugar. Você pode desfazer.",
    ),
    (
        Key::ScenesRemoveInstanceMany,
        "Remover “{name}”? A fonte continua em {count} outros lugares. Você pode \
         desfazer.",
    ),
    (
        Key::ScenesRemoveGroupOne,
        "Remover “{name}” e o item que está dentro? As fontes que não são usadas em \
         outro lugar também saem. Você pode desfazer.",
    ),
    (
        Key::ScenesRemoveGroupMany,
        "Remover “{name}” e os {inside} itens que estão dentro? As fontes que não são \
         usadas em outro lugar também saem. Você pode desfazer.",
    ),
    (
        Key::ScenesRemoveItems,
        "Remover {count} itens? As fontes que não são usadas em outro lugar também \
         saem. Você pode desfazer.",
    ),
    (
        Key::ScenesRemoveItemsGroupedOne,
        "Remover {count} itens e {inside} item agrupado? As fontes que não são usadas \
         em outro lugar também saem. Você pode desfazer.",
    ),
    (
        Key::ScenesRemoveItemsGroupedMany,
        "Remover {count} itens e {inside} itens agrupados? As fontes que não são \
         usadas em outro lugar também saem. Você pode desfazer.",
    ),
    (Key::ScenesNameTaken, "Outra cena já tem este nome."),
    (Key::ScenesNameEmpty, "Digite um nome."),
    (Key::ScenesNameTooLong, "Use no máximo {max} caracteres."),
    (Key::ScenesNameControl, "Remova os caracteres de controle."),
    (Key::ScenesCycle, "Uma cena não pode conter a si mesma."),
    (
        Key::ScenesNestTooDeep,
        "As cenas podem ser aninhadas em no máximo {max} níveis.",
    ),
    (
        Key::ScenesGroupInGroup,
        "Um grupo não pode ficar dentro de outro.",
    ),
    (
        Key::ScenesGroupNotUniform,
        "Os itens não podem entrar nem sair de um grupo esticado de forma desigual.",
    ),
    (Key::ScenesLocked, "O item está bloqueado."),
    (
        Key::DeviceLooking,
        "Procurando câmeras e placas de captura…",
    ),
    (
        Key::DeviceNoneFound,
        "Nenhuma câmera ou placa de captura encontrada.",
    ),
    (
        Key::DeviceChosenMissing,
        "O dispositivo escolhido não está conectado.",
    ),
    (
        Key::DeviceUnsupported,
        "Câmeras e placas de captura ainda não são compatíveis com este sistema.",
    ),
    (Key::DeviceNotConnected, "O dispositivo não está conectado."),
    (
        Key::DeviceAccessDenied,
        "O acesso à câmera está desativado nas configurações de privacidade do sistema.",
    ),
    (
        Key::DeviceBusy,
        "Outro aplicativo está usando o dispositivo.",
    ),
    (Key::DeviceUnreadable, "Não foi possível ler o dispositivo."),
    (Key::DeviceFormat, "Formato"),
    (
        Key::DeviceReadingFormats,
        "Lendo os formatos do dispositivo…",
    ),
    (Key::DeviceAutomatic, "Automático"),
    (Key::DeviceMoreNotListed, "Mais {count} fora da lista."),
    (
        Key::DeviceClosestFormat,
        "O formato escolhido não é oferecido: o mais próximo é usado.",
    ),
    (Key::DeviceRunsIn, "Funciona em {mode}, {format}."),
    (Key::DeviceReadFormats, "Ler os formatos de novo"),
    (Key::DeviceOtherFormat, "Outro formato"),
    (
        Key::DeviceOtherFormatSentence,
        "O Open Record já usa este dispositivo em {mode}. Enquanto isso, esta fonte \
         mostra essa imagem.",
    ),
    (Key::SlideshowNoImage, "Nenhuma imagem escolhida."),
    (Key::SlideshowOneImage, "{count} imagem"),
    (Key::SlideshowImages, "{count} imagens"),
    (Key::PlaylistOneVideo, "{count} vídeo"),
    (Key::PlaylistVideos, "{count} vídeos"),
    (Key::SlideshowAFolder, "Uma pasta"),
    (Key::SlideshowFolder, "Pasta: {name}"),
    (Key::SlideshowChooseImages, "Escolher imagens…"),
    (Key::SlideshowChooseFolder, "Escolher pasta…"),
    (Key::SlideshowDuration, "Duração"),
    (Key::SlideshowOther, "Outra"),
    (Key::SlideshowTransition, "Transição"),
    (Key::SlideshowCut, "Corte"),
    (Key::SlideshowFade, "Fade"),
    (Key::SlideshowAtTheEnd, "No final"),
    (Key::SlideshowLoop, "Repetir"),
    (Key::SlideshowStop, "Parar"),
    (Key::SlideshowShuffle, "Ordem aleatória"),
    (Key::SlideshowOn, "Ativado"),
    (Key::SlideshowOff, "Desativado"),
    (
        Key::SlideshowTooMany,
        "Uma apresentação de slides mostra no máximo {max} imagens: escolha menos, ou \
         a pasta delas.",
    ),
    (
        Key::SlideshowBadPath,
        "O caminho deste arquivo não pode ser usado.",
    ),
    (Key::SlideshowChoosePrompt, "Escolher"),
    (
        Key::SlideshowNoDialog,
        "A janela de arquivos do sistema não abriu.",
    ),
    (Key::MediaAddVideosFirst, "Adicione vídeos primeiro"),
    (Key::MediaAddVideos, "Adicionar vídeos…"),
    (Key::MediaAddPrompt, "Adicionar"),
    (Key::MediaPlay, "Reproduzir"),
    (Key::MediaPause, "Pausar"),
    (Key::MediaPlaying, "Reproduzindo"),
    (Key::MediaPaused, "Em pausa"),
    (Key::MediaPrevious, "Anterior"),
    (Key::MediaNext, "Próximo"),
    (Key::MediaOrder, "Ordem"),
    (Key::MediaInOrder, "Em ordem"),
    (Key::MediaShuffled, "Aleatória"),
    (Key::MediaWhenShown, "Ao aparecer"),
    (Key::MediaRestart, "Recomeçar"),
    (Key::MediaResume, "Retomar"),
    (Key::MediaPlayOn, "Continuar tocando"),
    (Key::MediaNoVideo, "Nenhum vídeo escolhido."),
    (Key::MediaVideos, "Vídeos"),
    (Key::MediaMoreVideos, "E mais {count}."),
    (Key::MediaOneVideo, "A lista tem um vídeo"),
    (
        Key::MediaPlayingEarlier,
        "Mover o vídeo em reprodução para antes",
    ),
    (
        Key::MediaPlayingLater,
        "Mover o vídeo em reprodução para depois",
    ),
    (Key::MediaRemovePlaying, "Remover o vídeo em reprodução"),
    (
        Key::MediaPlayingFile,
        "Reproduzindo {number} de {count}: {name}",
    ),
    (
        Key::MediaNotPlaying,
        "Sem reprodução: a playlist toca enquanto a cena dela é exibida.",
    ),
    (
        Key::MediaVideoBadPath,
        "O caminho de um arquivo não pode ser usado.",
    ),
    (
        Key::MediaPlaylistFull,
        "A playlist já tem o máximo de vídeos possível.",
    ),
    (Key::MediaNoAudio, "Nenhum arquivo de áudio escolhido."),
    (
        Key::MediaAudioHeard,
        "Sai pelo mixer enquanto a cena dele é exibida. Arquivos WAV, MP3, AAC, FLAC e \
         WMA.",
    ),
    (Key::MediaChooseAudio, "Escolher arquivo de áudio…"),
    (Key::SourceKindNetwork, "Transmissão de rede"),
    (Key::NetworkNoAddress, "Nenhum endereço digitado."),
    (
        Key::NetworkHow,
        "As imagens de um endereço http ou https, sem o som.",
    ),
    (Key::NetworkType, "Digitar o endereço…"),
    (Key::NetworkField, "Endereço da transmissão"),
    (
        Key::NetworkRefused,
        "Digite um endereço que comece com http:// ou https://, sem nome nem senha.",
    ),
    (Key::MediaSoundNone, "Este arquivo não tem som."),
    (
        Key::MediaSoundFormat,
        "Sem som: este computador não tem decodificador para o som deste arquivo.",
    ),
    (
        Key::MediaSoundMissing,
        "Sem som: o arquivo não foi encontrado.",
    ),
    (
        Key::MediaSoundUnreadable,
        "Sem som: não foi possível ler o som deste arquivo.",
    ),
    (Key::MediaSoundOfFile, "{name}: {problem}"),
    (
        Key::MediaSoundNoRoom,
        "Sem som: o mixer não tem espaço para outra fonte. Remova uma no patchbay e \
         depois troque de cena.",
    ),
];
