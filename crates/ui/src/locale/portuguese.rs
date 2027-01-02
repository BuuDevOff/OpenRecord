//! The Portuguese table of the catalog, as Brazil writes it: "você", no
//! space before `:`, `;`, `?` and `!`, and typographic quotation marks.

use super::Key;

/// The tables of the language, one per area.
pub(super) const TABLES: &[&[(Key, &str)]] = &[
    TABLE,
    super::portuguese_settings::TABLE,
    super::portuguese_shell::TABLE,
    super::portuguese_production::TABLE,
    super::portuguese_audio::TABLE,
    super::portuguese_search::TABLE,
    super::portuguese_projectors::TABLE,
    super::portuguese_recovery::TABLE,
    super::portuguese_library::TABLE,
    super::portuguese_marketplace::TABLE,
    super::portuguese_indicators::TABLE,
    super::portuguese_scenes::TABLE,
    super::portuguese_inspector::TABLE,
    super::portuguese_transform::TABLE,
    super::portuguese_browser::TABLE,
    super::portuguese_chat::TABLE,
    super::portuguese_delay::TABLE,
    super::portuguese_delay_control::TABLE,
    super::portuguese_stats::TABLE,
    super::portuguese_studio::TABLE,
    super::portuguese_widgets::TABLE,
    super::portuguese_motion::TABLE,
    super::portuguese_notices::TABLE,
    super::portuguese_output::TABLE,
    super::portuguese_plugins::TABLE,
    super::portuguese_plugin_actions::TABLE,
    super::portuguese_startup::TABLE,
    super::portuguese_upkeep::TABLE,
    super::portuguese_adaptive::TABLE,
    super::portuguese_processing::TABLE,
    super::portuguese_rail::TABLE,
    super::portuguese_keys::TABLE,
    super::portuguese_hotkeys::TABLE,
    super::portuguese_causes::TABLE,
    super::portuguese_destinations::TABLE,
    super::portuguese_platforms::TABLE,
    super::portuguese_backup::TABLE,
    super::portuguese_other_programs::TABLE,
    super::portuguese_import_report::TABLE,
    super::portuguese_setting_controls::TABLE,
    super::portuguese_card_effects::TABLE,
    super::portuguese_controls::TABLE,
    super::portuguese_effects::TABLE,
    super::portuguese_inspect::TABLE,
    super::portuguese_service::TABLE,
    super::portuguese_software_encoding::TABLE,
    super::portuguese_refusals::TABLE,
    super::portuguese_transports::TABLE,
    super::portuguese_panels::TABLE,
    super::portuguese_inputs::TABLE,
    super::portuguese_upload::TABLE,
    super::portuguese_setup::TABLE,
    super::portuguese_welcome::TABLE,
    super::portuguese_source_recordings::TABLE,
    super::portuguese_automation::TABLE,
    super::portuguese_layers::TABLE,
];

/// The keys whose Portuguese text is the English one: names and words
/// Portuguese spells the same way. The catalog's tests check that every
/// other key differs from its English text.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[
    Key::NamesExampleCanvas,
    Key::AdaptiveFloorChoice,
    Key::SimpleVia,
    Key::MixerTabPatchbay,
    Key::PanCentreShort,
    Key::MixerAddPlugins,
    Key::AutomationMacro,
    Key::AutomationRunLine,
    Key::AutomationDb,
    Key::AutomationOnMobile,
    Key::AutomationChromaKey,
    Key::AutomationPc,
    Key::AutomationMobile,
    Key::ChatBadgeVip,
    Key::ChatLinks,
    Key::ChatCount,
    Key::ChatEmoji,
    Key::ChatOutcome,
    Key::ChatTimeUtc,
    Key::PanelClipSeconds,
    Key::PanelClipMinutes,
    Key::PanelReplay,
    Key::PanelChat,
    Key::PanelUnderMib,
    Key::PanelMib,
    Key::PanelGib,
    Key::PanelNotDrawnOne,
    Key::PanelPcCanvas,
    Key::PanelMobileCanvas,
    Key::PanelLayout,
    Key::PanelLayoutNumber,
    Key::DelaySecondsValue,
    Key::DelayMarkMenu,
    Key::DelayQuickSentence,
    Key::DelayQuickMinutes,
    Key::DelayQuickMinutesSeconds,
    Key::DestPluginName,
    Key::DestRegionGlobal,
    Key::FxEq,
    Key::FxCompressor,
    Key::FxDelay,
    Key::FxReverb,
    Key::FxQ,
    Key::FxOption,
    Key::FxDetector,
    Key::FxRms,
    Key::HotkeysSpoken,
    Key::ImportReportCount,
    Key::ImportReportScript,
    Key::ImportReportRow,
    Key::IndicatorSpoken,
    Key::IndicatorJoin,
    Key::InspectMagenta,
    Key::InspectorChroma,
    Key::InspectorBlendNormal,
    Key::InspectorKnobName,
    Key::KeyNameCtrl,
    Key::KeyNameCmd,
    Key::KeyNameCommand,
    Key::KeyNameShift,
    Key::KeyNameAlt,
    Key::KeyNameOption,
    Key::KeyNameEsc,
    Key::KeyNameEnter,
    Key::KeyNameReturn,
    Key::KeyNameBackspace,
    Key::KeyNameDel,
    Key::KeyNameDelete,
    Key::KeyNameForwardDelete,
    Key::KeyNameMenu,
    Key::LayersDuration1000,
    Key::LibraryReplays,
    Key::LibraryZoom,
    Key::MarketplaceDownloads,
    Key::MarketplaceDownloadOne,
    Key::PairLine,
    Key::OtherChange,
    Key::OtherKbps,
    Key::OtherFps,
    Key::OtherSeconds,
    Key::PanelWindowTitle,
    Key::HotkeysPluginAction,
    Key::CategoryPlugins,
    Key::PluginsSizeBytes,
    Key::PluginsSizeKib,
    Key::PluginsSizeMib,
    Key::PluginsSizeGib,
    Key::StreamKbps,
    Key::StreamNoteJoin,
    Key::ChannelOffline,
    Key::ChannelDetail,
    Key::RailStatusLine,
    Key::RailOneItem,
    Key::RecoveryActionName,
    Key::SourceKindPlugin,
    Key::SlideshowFade,
    Key::MediaSoundOfFile,
    Key::ServiceSoftware,
    Key::ServiceBytes,
    Key::ServiceKb,
    Key::ServiceMb,
    Key::ServiceGb,
    Key::ServiceTb,
    Key::SettingPartOf,
    Key::PageVersion,
    Key::AccountsKind,
    Key::PlatformRegional,
    Key::AudioMono,
    Key::AudioKbps,
    Key::UpdateStepDownload,
    Key::UpdatePercent,
    Key::VideoSummary,
    Key::VideoRec709,
    Key::VideoRec601,
    Key::TitleBarBeta,
    Key::MarketplaceTitle,
    Key::MarketplaceWidgets,
    Key::SystemNoticeLine,
    Key::AppearanceMica,
    Key::AppearanceLayoutTitle,
    Key::SelectionPc,
    Key::SelectionMobile,
    Key::AudioDevicesBufferLabel,
    Key::ShellTabMarketplace,
    Key::SourceRecRunning,
    Key::SourceRecCodec,
    Key::SourceRecBitrateMbps,
    Key::StatsUpload,
    Key::StatsQuantiles,
    Key::StatsMegabits,
    Key::StudioSettingsLine,
    Key::StudioKindFade,
    Key::StudioKindStinger,
    Key::StudioTimed,
    Key::StudioWiped,
    Key::TransformX,
    Key::TransformY,
    Key::ScaleFilterBilinear,
    Key::UploadRelay,
    Key::WelcomeStepTour,
    Key::ChatWidgetLinks,
    Key::AlertAnimationFade,
    Key::AlertKindRaid,
];

/// The keys of the first areas with their Portuguese text: the Language section
/// and the Recording page.
const TABLE: &[(Key, &str)] = &[
    (Key::CommonSave, "Salvar"),
    (Key::CommonUseDefault, "Usar padrão"),
    (Key::LanguageSection, "Idioma"),
    (Key::LanguageTitle, "Idioma da interface"),
    (Key::LanguageSystem, "Sistema"),
    (
        Key::LanguageFollowsSystem,
        "Sistema segue o idioma de exibição deste computador: {language}.",
    ),
    (
        Key::LanguageSystemUnsupported,
        "O idioma de exibição deste computador ainda não é oferecido, então Sistema \
         usa o inglês.",
    ),
    (
        Key::LanguageSystemUnread,
        "O Open Record não conseguiu ler o idioma de exibição deste computador, então \
         Sistema usa o inglês.",
    ),
    (
        Key::LanguageNotSaved,
        "Não foi possível salvar o idioma: {reason}.",
    ),
    (Key::RecordingTitle, "Gravação"),
    (
        Key::RecordingNoteMemory,
        "Para onde vão as gravações. Sua escolha é esquecida quando o Open Record \
         fecha.",
    ),
    (
        Key::RecordingFactCapture,
        "No Windows, Gravar captura a cena no ar; sem cena, captura o monitor \
         principal.",
    ),
    (
        Key::RecordingFactScene,
        "Gravar captura a cena no ar; sem cena, o monitor principal.",
    ),
    (
        Key::RecordingFactDisplay,
        "Neste computador, Gravar usa o codificador por software: captura o monitor \
         principal, seja qual for o conteúdo da cena.",
    ),
    (Key::FolderSection, "Pasta"),
    (Key::FolderLabel, "Pasta das gravações"),
    (Key::FolderReading, "Lendo a configuração da pasta…"),
    (Key::FolderNone, "Nenhuma pasta"),
    (
        Key::FolderDialogFailed,
        "Não foi possível escolher uma pasta: a janela de seleção não abriu.",
    ),
    (
        Key::FolderDefaultNotMade,
        "Esta pasta é criada na sua primeira gravação.",
    ),
    (
        Key::FolderChosenMissing,
        "Esta pasta não foi encontrada. Se ela estiver em outra unidade, conecte-a.",
    ),
    (Key::FolderChoose, "Escolher…"),
    (
        Key::FolderChooseDescription,
        "Escolher a pasta para onde vão as gravações.",
    ),
    (
        Key::FolderResetDescription,
        if cfg!(target_os = "macos") {
            "Voltar a gravar em Open Record, na sua pasta Filmes."
        } else {
            "Voltar a gravar em Open Record, na sua pasta Vídeos."
        },
    ),
    (Key::FolderOpen, "Abrir pasta"),
    (Key::FolderOpenDescription, "Abrir a pasta das gravações."),
    (Key::FolderPrompt, "Escolher"),
    (
        Key::FolderOriginOverride,
        "Definida para esta sessão por OPENRECORD_RECORDINGS_DIR (versão de \
         depuração); sua escolha vale quando a variável for removida.",
    ),
    (Key::FolderOriginChosen, "Escolhida por você."),
    (
        Key::FolderOriginDefault,
        if cfg!(target_os = "macos") {
            "O padrão: Open Record na sua pasta Filmes."
        } else {
            "O padrão: Open Record na sua pasta Vídeos."
        },
    ),
    (
        Key::FolderOriginNoVideos,
        if cfg!(target_os = "macos") {
            "Este sistema não indica uma pasta Filmes. Escolha uma."
        } else {
            "Este sistema não indica uma pasta Vídeos. Escolha uma."
        },
    ),
    (
        Key::FolderOriginUnreadable,
        "Escolha uma pasta, ou use a padrão, para salvar a configuração de novo.",
    ),
    (
        Key::FolderRefused,
        "Não foi possível usar essa pasta. {problem}",
    ),
    (
        Key::FolderNotSavedDefault,
        "Não foi possível salvar a pasta padrão: {reason}.",
    ),
    (
        Key::FolderNotSavedChosen,
        "Não foi possível salvar essa pasta: {reason}.",
    ),
    (
        Key::FolderUnavailable,
        "Escolher uma pasta de gravações não está disponível nesta versão.",
    ),
    (
        Key::FolderProblemNoFolder,
        if cfg!(target_os = "macos") {
            "Não há uma pasta Filmes."
        } else {
            "Não há uma pasta Vídeos."
        },
    ),
    (
        Key::FolderProblemSettingUnreadable,
        "Não é possível ler a configuração da pasta.",
    ),
    (
        Key::FolderProblemUnavailable,
        "A pasta não está disponível.",
    ),
    (
        Key::FolderProblemNotAFolder,
        "Um arquivo tem o nome da pasta.",
    ),
    (Key::FolderProblemDenied, "Sem permissão para a pasta."),
    (
        Key::FolderProblemProtected,
        "O Windows protege esta pasta. Permita o Open Record em Segurança do Windows, \
         Acesso controlado a pastas, ou escolha outra pasta.",
    ),
    (Key::FolderProblemReadOnly, "A pasta é somente leitura."),
    (Key::FolderProblemFull, "O disco está cheio."),
    (Key::FolderProblemNotMade, "Não foi possível criar a pasta."),
    (
        Key::FolderProblemNotWritable,
        "Não é possível gravar na pasta.",
    ),
    (Key::NamesSection, "Nomes de arquivos"),
    (Key::NamesField, "Modelo de nome de arquivo"),
    (
        Key::NamesHelp,
        "Use {date}, {time}, {canvas}, {scene} e {counter}. Um nome já usado recebe um \
         número; nenhum arquivo é substituído.",
    ),
    (Key::NamesReading, "Lendo o modelo de nome de arquivo…"),
    (
        Key::NamesSaved,
        "Salvo. A próxima gravação usa este modelo no nome.",
    ),
    (Key::NamesExample, "Por exemplo: {name}"),
    (Key::NamesExampleCanvas, "PC"),
    (Key::NamesExampleScene, "Jogo"),
    (
        Key::NamesNotSaved,
        "Não foi possível salvar o modelo: {reason}.",
    ),
    (
        Key::NamesUnavailable,
        "Os modelos de nome de arquivo não podem ser salvos nesta versão.",
    ),
    (Key::TemplateEmpty, "Digite um modelo de nome de arquivo."),
    (Key::TemplateTooLong, "Use no máximo 100 caracteres."),
    (
        Key::TemplateForbiddenCharacter,
        "Remova estes caracteres: / \\ : * ? \" < > |.",
    ),
    (
        Key::TemplateControlCharacter,
        "Remova os caracteres de controle.",
    ),
    (
        Key::TemplateUnmatchedBrace,
        "Feche cada chave, ou escreva {{ ou }}.",
    ),
    (
        Key::TemplateUnknownToken,
        "Use somente {date}, {time}, {canvas}, {scene} e {counter}.",
    ),
    (Key::SpaceSection, "Espaço em disco"),
    (Key::SpaceWarnLabel, "Avisar de pouco espaço abaixo de"),
    (Key::SpaceStopLabel, "Parar abaixo de"),
    (
        Key::SpaceWarnHelp,
        "Gravar avisa que há pouco espaço abaixo deste espaço livre, em GB.",
    ),
    (
        Key::SpaceStopHelp,
        "A gravação para, e não começa, abaixo deste espaço livre, em GB. Ela pode \
         parar antes se estiver gravando rápido.",
    ),
    (Key::SpaceReading, "Lendo os limites de espaço em disco…"),
    (
        Key::SpaceSaved,
        "Salvo. A próxima gravação usa estes limites.",
    ),
    (Key::SpaceNotANumber, "Digite um número inteiro de GB."),
    (Key::SpaceStopTooLow, "Pare com 1 GB ou mais."),
    (
        Key::SpaceWarnNotAbove,
        "Avise acima do limite de parada, para o aviso vir primeiro.",
    ),
    (Key::SpaceTooHigh, "Use 1024 GB ou menos."),
    (
        Key::SpaceStopTooHigh,
        "Pare abaixo de 1024 GB, para o aviso poder vir primeiro.",
    ),
    (Key::SpaceUseDefaults, "Usar padrões"),
    (
        Key::SpaceNotSaved,
        "Não foi possível salvar os limites: {reason}.",
    ),
    (Key::OutputSection, "Saída"),
    (Key::OutputReading, "Lendo as configurações de saída…"),
    (Key::OutputContainerLabel, "Formato de gravação"),
    (
        Key::OutputContainerHelp,
        "MP4 clássico e MOV são finalizados quando a gravação para. Os outros formatos \
         resistem a uma falha do jeito que estão.",
    ),
    (
        Key::OutputWebmHelp,
        "WebM precisa de imagem AV1 ou VP9 e som Opus.",
    ),
    (Key::OutputSaved, "Salvo."),
    (
        Key::OutputNotSaved,
        "Não foi possível salvar a escolha: {reason}.",
    ),
    (Key::ReplaySection, "Buffer de replay"),
    (Key::ReplaySecondsLabel, "Duração do replay, em segundos"),
    (
        Key::ReplaySecondsHelp,
        "Quantos segundos um replay salvo contém, de 1 a 1200.",
    ),
    (Key::ReplayMemoryLabel, "Memória do replay, em MB"),
    (
        Key::ReplayMemoryHelp,
        "O máximo de memória que o replay ocupa, de 1 a 4096 MB. 64 MB guardam 15 \
         segundos a até cerca de 30 Mbit/s.",
    ),
    (
        Key::ReplayStreamOnly,
        "Neste computador, o replay guarda o que Entrar ao vivo transmite: uma \
         gravação sozinha não o preenche.",
    ),
    (Key::ClipsSection, "Clipes salvos"),
    (Key::ClipLengths, "Clipes mais curtos"),
    (
        Key::ClipLengthsHelp,
        "Uma duração por atalho. Mude as teclas em Atalhos.",
    ),
    (
        Key::ClipLengthLabel,
        "{shortcut} salva os últimos (segundos)",
    ),
    (
        Key::ClipLengthHelp,
        "De 1 a 1200 segundos. Um clipe começa em um quadro-chave, então pode ter até \
         dois segundos a mais.",
    ),
    (Key::ClipTracks, "Faixas de áudio nos clipes"),
    (Key::ClipEveryTrack, "Todas as faixas gravadas"),
    (
        Key::ClipTracksHelp,
        "O som mantido em cada clipe. Escolha no mixer o que alimenta uma faixa.",
    ),
    (
        Key::ClipNoTrack,
        "Os clipes não têm som: nenhuma faixa foi escolhida.",
    ),
    (Key::ClipGame, "Mostrar o jogo em tela cheia"),
    (
        Key::ClipGameHelp,
        "Os clipes mostram o jogo ou aplicativo que ocupa a tela inteira. Enquanto você grava ou transmite, mostram sua cena.",
    ),
    (Key::ClipNotice, "Mostrar um aviso sobre o jogo"),
    (
        Key::ClipNoticeHelp,
        "Oculto enquanto você grava ou transmite. Um jogo em tela cheia exclusiva pode \
         cobrir o aviso.",
    ),
    (Key::ClipSound, "Tocar um som"),
    (
        Key::ClipSoundHelp,
        "Sem som enquanto você grava ou transmite. Um clipe salvo logo depois pode \
         conter esse som.",
    ),
    (Key::ClipGames, "Jogos"),
    (
        Key::ClipWithGames,
        "Manter clipes prontos enquanto um jogo estiver aberto",
    ),
    (
        Key::ClipWithGamesHelp,
        "Os clipes começam quando um jogo ocupa a tela inteira e param quando ele fecha. Desativá-los na Produção vale até esse jogo fechar.",
    ),
    (Key::ClipGameFolders, "Uma pasta por jogo"),
    (
        Key::ClipGameFoldersHelp,
        "Os clipes recebem o nome do jogo. Esta opção também os coloca em uma pasta \
         com esse nome.",
    ),
    (Key::ClipPrograms, "Programas vistos em tela cheia"),
    (
        Key::ClipProgramsHelp,
        "Corrija um nome ou desative o que não é jogo. A lista fica neste computador.",
    ),
    (
        Key::ClipProgramsNone,
        "Nenhum ainda. Eles aparecem aqui quando os clipes estiverem ativados.",
    ),
    (Key::ClipProgramName, "Nome de {program}"),
    (Key::ClipProgramGame, "{program} é um jogo"),
    (Key::ClipProgramForget, "Esquecer"),
    (Key::ClipProgramForgetName, "Esquecer {program}"),
    (Key::ClipProgramsNotKept, "Não foi possível salvar a lista."),
    (Key::ClipLimit, "Limitar o espaço que os clipes ocupam"),
    (Key::ClipOnDisk, "Guardar clipes longos no disco"),
    (
        Key::ClipOnDiskHelp,
        "Os últimos momentos ficam em um arquivo na pasta do Atraso instantâneo em vez da memória, então uma duração de vários minutos é guardada inteira. Há gravação no disco o tempo todo enquanto os clipes estão ativados. O arquivo é removido quando o Open Record é encerrado.",
    ),
    (Key::ClipOnDiskNow, "O arquivo ocupa {size}\u{a0}GB agora."),
    (
        Key::ClipLimitHelp,
        "Depois de um aviso, os clipes mais antigos vão para a Lixeira, onde ocupam o \
         disco até você esvaziá-la. Os favoritos ficam e não contam.",
    ),
    (Key::ClipLimitField, "Espaço para clipes, em GB"),
    (
        Key::ClipLimitFieldHelp,
        "Clipes salvos antes desta versão não contam.",
    ),
    (
        Key::ClipLimitRange,
        "Digite um número inteiro de 1 a 100.000.",
    ),
    (Key::ClipCanvases, "Tela dos clipes"),
    (
        Key::ClipCanvasesHelp,
        "Com as duas, um clipe gera dois arquivos, e os clipes usam o dobro da memória \
         e um segundo codificador. A tela Mobile mostra a cena dela, nunca o jogo em \
         tela cheia.",
    ),
    (
        Key::ClipInBackground,
        "Continuar com os clipes ao fechar a janela",
    ),
    (
        Key::ClipInBackgroundHelp,
        "Enquanto os clipes ficam prontos, fechar a janela só a oculta, a menos que você esteja gravando ou transmitindo. O ícone perto do relógio a traz de volta ou encerra o Open Record.",
    ),
    (Key::ClipWithSystem, "Iniciar com o Windows"),
    (
        Key::ClipWithSystemHelp,
        "A janela fica oculta se os clipes continuarem sem ela.",
    ),
    (
        Key::ClipWithSystemRefused,
        "Desativado no Windows. Reative em Configurações > Aplicativos > Inicialização.",
    ),
    (
        Key::ClipWithSystemFailed,
        "O Windows não permitiu a alteração.",
    ),
    (Key::ClipsLabel, "Manter clipes prontos"),
    (Key::ClipsOff, "Ao gravar ou transmitir"),
    (Key::ClipsOn, "Sempre"),
    (
        Key::ClipsHelp,
        "Guarda os últimos momentos na memória sem gravar. Pressione {shortcut} para \
         salvá-los.",
    ),
    (Key::ReplayNotANumber, "Digite um número inteiro."),
    (Key::ReplaySecondsOutOfRange, "Use de 1 a 1200 segundos."),
    (Key::ReplayMemoryOutOfRange, "Use de 1 a 4096 MB."),
    (Key::RemuxLabel, "Converter gravações concluídas"),
    (
        Key::RemuxHelp,
        "MP4 clássico copia cada gravação concluída para um MP4 clássico ao lado dela, \
         quando há espaço no disco. A gravação original é mantida.",
    ),
    (Key::RemuxOff, "Desativado"),
    (Key::RemuxClassicMp4, "MP4 clássico"),
    (Key::SplitSection, "Divisão em arquivos"),
    (
        Key::SplitHelp,
        "Começa um novo arquivo ao atingir um dos limites. Deixe os dois vazios para \
         gravar um arquivo só.",
    ),
    (Key::SplitMinutesLabel, "Novo arquivo após, em minutos"),
    (
        Key::SplitMinutesHelp,
        "Vazio para não limitar o tempo, ou de 1 a 1440 minutos, sem contar as pausas.",
    ),
    (Key::SplitSizeLabel, "Novo arquivo após, em MB"),
    (
        Key::SplitSizeHelp,
        "Vazio para não limitar o tamanho, ou de 100 a 1048576 MB. Um arquivo passa um \
         pouco disso.",
    ),
    (Key::SplitReading, "Lendo a divisão em arquivos…"),
    (
        Key::SplitNotANumber,
        "Digite um número inteiro ou deixe vazio.",
    ),
    (Key::SplitMinutesOutOfRange, "Use de 1 a 1440 minutos."),
    (Key::SplitSizeOutOfRange, "Use de 100 a 1048576 MB."),
    (Key::SplitTurnOff, "Desativar"),
    (Key::SplitSaved, "Salvo."),
    (
        Key::SplitNotSaved,
        "Não foi possível salvar a divisão em arquivos: {reason}.",
    ),
];
