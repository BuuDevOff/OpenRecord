//! The Portuguese texts of `english_shell.rs`.

use super::Key;

/// The keys of the frame with their Portuguese text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::TitleBarAlpha, "alfa"),
    (Key::TitleBarBeta, "beta"),
    (Key::TitleBarDeveloperMode, "modo-desenvolvedor"),
    (Key::TitleBarMinimize, "Minimizar"),
    (Key::TitleBarMaximize, "Maximizar"),
    (Key::TitleBarRestore, "Restaurar"),
    (Key::TitleBarClose, "Fechar"),
    (Key::MarketplaceTitle, "Marketplace"),
    (Key::MarketplaceSources, "Fontes"),
    (Key::MarketplaceAudioEffects, "Efeitos de áudio"),
    (Key::MarketplaceWidgets, "Widgets"),
    (Key::MarketplaceDestinations, "Destinos"),
    (Key::MarketplaceThemes, "Temas"),
    (
        Key::MarketplacePlanned,
        "As categorias em que um registro vai organizar os plugins:",
    ),
    (
        Key::MarketplaceNoRegistry,
        "Nenhum registro de plugins configurado",
    ),
    (
        Key::MarketplaceNoRegistryBody,
        "Um registro é uma lista de plugins na internet. Nenhum está configurado neste \
         computador, então não há nada para explorar, buscar ou atualizar aqui.",
    ),
    (
        Key::MarketplaceCannotBrowse,
        "Esta versão não consegue explorar um registro",
    ),
    (
        Key::MarketplaceCannotBrowseBody,
        "Seu plugin-trust.json indica um registro, mas esta versão não se conecta a \
         nenhum. Nada foi enviado a ele.",
    ),
    (
        Key::MarketplaceFromFile,
        "Você pode instalar um plugin que tenha em arquivos em Configurações > Plugins.",
    ),
    (
        Key::MarketplaceRights,
        "Um plugin é executado como um programa, com os seus direitos, ou em uma \
         sandbox, só com as permissões que pede. O Open Record informa qual é o caso, \
         verifica os arquivos e a assinatura de quem publicou, e pergunta a você antes \
         de executar.",
    ),
    (Key::MarketplaceOpenPlugins, "Abrir Configurações > Plugins"),
    (Key::SystemTitle, "Sistema"),
    (
        Key::SystemIntro,
        "O que este computador oferece ao Open Record. Quando falta algo, o Open \
         Record usa a próxima opção listada aqui.",
    ),
    (Key::SystemChecking, "Verificando este computador…"),
    (
        Key::SystemNotWired,
        "Esta versão não verifica o computador.",
    ),
    (Key::SystemFound, "Encontrado"),
    (Key::SystemUsed, "Usado"),
    (Key::SystemCheckAgain, "Verificar de novo"),
    (Key::SystemCheckingButton, "Verificando…"),
    (
        Key::SystemAllPreferred,
        "Tudo o que o Open Record prefere está disponível.",
    ),
    (Key::SystemNoticeLine, "{severity}: {notice}"),
    (Key::SystemSeverityError, "Erro"),
    (Key::SystemSeverityWarning, "Aviso"),
    (Key::SystemSeverityNote, "Observação"),
    (Key::SystemAvailable, "Disponível"),
    (Key::SystemUnavailable, "Indisponível"),
    (Key::SystemNotChecked, "Não verificado neste sistema"),
    (Key::SystemNotUsed, "Não usado neste sistema"),
    (Key::SystemNone, "Nenhum"),
    (Key::SystemLabelOs, "Sistema operacional"),
    (Key::SystemOsUnread, "Não foi possível ler"),
    (Key::SystemLabelAdapter, "Placa de vídeo"),
    (Key::SystemAdaptersNone, "Nenhuma encontrada"),
    (Key::SystemAdaptersUnlisted, "Não listadas neste sistema"),
    (Key::SystemAdapterGb, "{count} GB de memória de vídeo"),
    (Key::SystemAdapterMb, "{count} MB de memória de vídeo"),
    (Key::SystemAdapterSoftware, "por software"),
    (
        Key::SystemDirect3dHardware,
        "Dispositivo de hardware, nível de recursos {level}; {warp}",
    ),
    (
        Key::SystemDirect3dNoHardware,
        "Nenhum dispositivo de hardware; {warp}",
    ),
    (
        Key::SystemWarpAvailable,
        "rasterizador por software (WARP) disponível",
    ),
    (
        Key::SystemWarpUnavailable,
        "sem rasterizador por software (WARP)",
    ),
    (
        Key::SystemWarpUnknown,
        "rasterizador por software (WARP) não verificado",
    ),
    (Key::SystemLabelNvenc, "Codificador NVIDIA"),
    (
        Key::SystemNvencPresent,
        "Driver instalado, API NVENC {major}.{minor}",
    ),
    (
        Key::SystemNvencTooOld,
        "Driver antigo demais, API NVENC {major}.{minor}",
    ),
    (Key::SystemNvencAbsent, "Nenhum driver NVIDIA"),
    (Key::SystemLabelTransparency, "Transparência das janelas"),
    (Key::SystemLabelCapture, "Captura de monitor"),
    (
        Key::SystemCaptureDuplication,
        "Desktop Duplication, somente monitores",
    ),
    (Key::SystemLabelDrawing, "Desenho"),
    (
        Key::SystemRenderHardware,
        "Placa de vídeo, Direct3D 11 em {level}",
    ),
    (
        Key::SystemRenderWarp,
        "Rasterizador por software (WARP), mais lento",
    ),
    (Key::SystemLabelEncoder, "Codificador de vídeo"),
    (Key::SystemEncoderSoftware, "Codificador por software"),
    (
        Key::SystemEncoderWindows,
        "Codificador H.264 do Windows, na placa de vídeo quando possível",
    ),
    (Key::SystemEncoderOnOutput, "Indicado na página Saída"),
    (Key::SystemLabelSurfaces, "Superfícies das janelas"),
    (
        Key::SystemSurfacesGlass,
        "Vidro, conforme definido em Aparência",
    ),
    (
        Key::SystemSurfacesOpaque,
        "Recomendamos o modo opaco: o sistema não consegue mostrar o vidro",
    ),
    (
        Key::SystemNoticeUnsupportedWindows,
        "Esta versão do Windows não é compatível. O Open Record exige o Windows 10 ou \
         mais recente.",
    ),
    (
        Key::SystemNoticeUnknownOs,
        "Não foi possível ler a versão do sistema.",
    ),
    (
        Key::SystemNoticeNoVirtualCamera,
        "A câmera virtual exige o Windows 11.",
    ),
    (
        Key::SystemNoticeCaptureByDuplication,
        "O Windows.Graphics.Capture não está disponível, então os monitores são \
         capturados com o Desktop Duplication e as janelas não podem ser capturadas.",
    ),
    (
        Key::SystemNoticeNoScreenCapture,
        "Nenhuma forma de capturar um monitor foi encontrada.",
    ),
    (
        Key::SystemNoticeSoftwareRendering,
        "Nenhuma placa de vídeo consegue desenhar com o Direct3D 11, então o \
         rasterizador por software faz isso no lugar. As prévias e as saídas devem \
         ficar lentas.",
    ),
    (
        Key::SystemNoticeSoftwareAdapter,
        "A placa de vídeo padrão é emulada por software. Instalar o driver de vídeo \
         deixa o desenho mais rápido.",
    ),
    (
        Key::SystemNoticeNoDirect3d11,
        "O Direct3D 11 não está disponível, então nada pode ser desenhado.",
    ),
    (
        Key::SystemNoticeNvencDriverTooOld,
        "O driver NVIDIA é antigo demais para o codificador NVIDIA. Atualizá-lo torna \
         o codificador disponível.",
    ),
    (
        Key::SystemNoticeSoftwareEncoding,
        "Os vídeos são codificados por software, o que usa mais CPU.",
    ),
    (
        Key::SystemNoticeOpaqueWindows,
        "O sistema não consegue mostrar janelas translúcidas. As superfícies opacas, \
         em Aparência, ficam melhores aqui.",
    ),
    (Key::AppearanceThemeTitle, "Tema"),
    (Key::AppearanceDarkGlass, "Vidro escuro"),
    (Key::AppearanceLightGlass, "Vidro claro"),
    (Key::AppearanceGlassTitle, "Vidro"),
    (
        Key::AppearanceHighContrast,
        "O alto contraste está ativado nas configurações deste computador, então o \
         Open Record usa cores opacas de alto contraste, sem luzes, e as configurações \
         de vidro abaixo não têm efeito. Elas voltam a valer quando você o desativar.",
    ),
    (
        Key::AppearanceNoTransparency,
        "Os efeitos de transparência estão desativados nas configurações deste \
         computador, então o Open Record usa superfícies opacas, e a opacidade e o \
         desfoque abaixo não têm efeito. Eles voltam a valer quando você ativar os \
         efeitos.",
    ),
    (Key::AppearanceOpacity, "Opacidade da janela"),
    (
        Key::AppearanceOpacityCaption,
        "Quanto da área de trabalho aparece através da janela.",
    ),
    (Key::AppearanceBlur, "Desfoque do fundo"),
    (
        Key::AppearanceBlurCaption,
        "Desfoca o que está atrás da janela.",
    ),
    (Key::AppearanceLight, "Luz ambiente"),
    (
        Key::AppearanceLightCaption,
        "Luz colorida e reflexos nas bordas.",
    ),
    (Key::AppearanceGlow, "Brilho"),
    (
        Key::AppearanceGlowCaption,
        "Halo ao redor dos controles ativos.",
    ),
    (Key::AppearanceMaterialTitle, "Material do desfoque"),
    (
        Key::AppearanceMaterialCaption,
        "Acrílico desfoca as janelas; Mica usa os tons do papel de parede.",
    ),
    (Key::AppearanceAcrylic, "Acrílico"),
    (Key::AppearanceMica, "Mica"),
    (Key::AppearanceOpaque, "Modo opaco"),
    (
        Key::AppearanceOpaqueCaption,
        "Superfícies sólidas em vez de vidro.",
    ),
    (Key::AppearanceOpaqueCanvases, "Telas opacas"),
    (
        Key::AppearanceOpaqueCanvasesCaption,
        "As prévias nunca mostram a área de trabalho.",
    ),
    (Key::AppearancePointerLight, "Luz do ponteiro"),
    (
        Key::AppearancePointerLightCaption,
        "O vidro reflete a luz do ponteiro.",
    ),
    (Key::AppearanceDisplayTitle, "Exibição"),
    (Key::AppearanceScaleTitle, "Escala da interface"),
    (
        Key::AppearanceScaleCaption,
        "Ajusta o tamanho do texto e dos controles até onde couber na janela.",
    ),
    (Key::AppearanceMotionTitle, "Animações"),
    (
        Key::AppearanceMotionCaption,
        "Sistema segue a configuração de animações deste computador.",
    ),
    (
        Key::AppearanceMotionCaptionUnread,
        "A configuração de animações deste computador não é lida aqui.",
    ),
    (Key::AppearanceMotionSystem, "Sistema"),
    (Key::AppearanceMotionFull, "Completas"),
    (Key::AppearanceMotionReduced, "Reduzidas"),
    (Key::AppearancePreviewQualityTitle, "Qualidade da prévia"),
    (
        Key::AppearancePreviewQualityCaption,
        "Quanto menor, menos pixels são desenhados na prévia.",
    ),
    (Key::PreviewQualityFull, "Completa"),
    (Key::PreviewQualityBalanced, "Equilibrada"),
    (Key::PreviewQualityLow, "Baixa"),
    (Key::AppearanceLayoutTitle, "Layout"),
    (
        Key::AppearanceLayoutCaption,
        "Reorganiza a aba Produção na hora.",
    ),
    (Key::AppearanceLayoutDefault, "Padrão"),
    (Key::AppearanceLayoutPreview, "Foco na prévia"),
    (Key::AppearanceLayoutMixer, "Mixer grande"),
    (
        Key::DisplayReadFailed,
        "Não foi possível ler as configurações de exibição, então os padrões são \
         usados: {error}.",
    ),
    (
        Key::DisplaySaveFailed,
        "Não foi possível salvar as configurações de exibição: {error}.",
    ),
    (Key::MenuUnavailable, "Indisponível: {reason}"),
    (Key::SelectionTitle, "Telas e faixas"),
    (
        Key::SelectionHelp,
        "Ambas grava dois arquivos, um por tela.",
    ),
    (Key::SelectionReading, "Lendo o que as gravações gravam…"),
    (Key::SelectionCanvas, "Tela"),
    (Key::SelectionPc, "PC"),
    (Key::SelectionMobile, "Mobile"),
    (Key::SelectionBoth, "Ambas"),
    (Key::SelectionEveryTrack, "Todas as faixas"),
    (
        Key::SelectionEveryTrackHelp,
        "Todas as faixas que o roteamento de áudio grava vão para os arquivos, \
         inclusive as adicionadas depois.",
    ),
    (
        Key::SelectionNoTrack,
        "Nenhuma faixa escolhida: os arquivos ficam sem som.",
    ),
    (
        Key::SelectionNoRouting,
        "O roteamento de áudio não carregou: todas as faixas são gravadas.",
    ),
    (
        Key::SelectionPcOnly,
        "Neste computador, Gravar usa o codificador por software, que grava apenas a \
         tela PC: Ambas grava só PC, e Mobile não inicia.",
    ),
    (
        Key::SelectionSaved,
        "Salvo. A próxima gravação já usa esta escolha.",
    ),
    (
        Key::SelectionNotSaved,
        "Não foi possível salvar o que as gravações gravam: {reason}.",
    ),
    (Key::TextInputShow, "Mostrar"),
    (Key::TextInputHide, "Ocultar"),
    (Key::TextInputShowNamed, "Mostrar {name}"),
    (Key::TextInputHideNamed, "Ocultar {name}"),
    (
        Key::AudioDevicesRefusedTitle,
        "O que você não pode ouvir aqui",
    ),
    (Key::AudioDevicesMeansOpening, "Abrindo…"),
    (Key::AudioDevicesBufferLabel, "Buffer"),
    (Key::AudioDevicesBufferName, "Buffer de {name}"),
    (
        Key::AudioDevicesMeansReconnecting,
        "Reconectando: o som parou.",
    ),
    (
        Key::AudioDevicesMeansGone,
        "Não conectado. Você volta a ouvir assim que ele retornar.",
    ),
    (
        Key::AudioDevicesMeansClosed,
        "Este aplicativo não está aberto. Você volta a ouvir quando ele abrir.",
    ),
    (
        Key::AudioDevicesBufferShared,
        "Funciona com {size}: outra entrada do Open Record já abriu este dispositivo \
         com {other}.",
    ),
    (
        Key::AudioDevicesBufferRefused,
        "Não é possível escolher o tamanho do buffer: {reason}.",
    ),
    (Key::AudioDevicesInputNotOpen, "ainda não aberta"),
    (
        Key::AudioDevicesProcessingWithEffects,
        "{processing}, sendo {effects} de efeitos",
    ),
    (
        Key::AudioDevicesLatency,
        "Você ouve com {total} de atraso: entrada {input}, processamento {processing}, \
         saída {output}.",
    ),
    (
        Key::AudioDevicesLatencyAtLeast,
        "Você ouve com pelo menos {total} de atraso: entrada {input}, processamento \
         {processing}; o dispositivo em que você escuta não informa o buffer.",
    ),
    (
        Key::AudioDevicesInputLate,
        "O buffer desta entrada é maior que a latência do motor de áudio, por isso só \
         se ouve silêncio.",
    ),
    (
        Key::AudioDevicesFeedbackLoopback,
        "ela grava o dispositivo em que você escuta, então você ouviria o som repetido \
         sem parar",
    ),
    (
        Key::AudioDevicesFeedbackSameDevice,
        "o microfone dela está no dispositivo em que você escuta, então haveria \
         microfonia",
    ),
    (Key::AudioDevicesAnotherInput, "outra entrada"),
    (Key::AudioDevicesKeptOff, "Você não ouve {name}: {reason}."),
    (
        Key::AudioDevicesSharesOne,
        "{names} compartilha uma mixagem com ela, então você também não ouve essa \
         entrada por essa mixagem.",
    ),
    (
        Key::AudioDevicesSharesMany,
        "{names} compartilham uma mixagem com ela, então você também não ouve essas \
         entradas por essa mixagem.",
    ),
    (
        Key::AudioDevicesMonitorBuffer,
        "Reproduz com um buffer de {size}.",
    ),
    (
        Key::AudioDevicesMonitorNoBuffer,
        "Este dispositivo não informa o tamanho do buffer.",
    ),
    (
        Key::AudioDevicesMonitorUnusable,
        "O dispositivo em que você escuta não pode ser usado: {reason}.",
    ),
    (
        Key::AudioDevicesReadFailed,
        "Não foi possível ler os dispositivos de áudio: {error}.",
    ),
    (
        Key::AudioDevicesBufferNotChanged,
        "O tamanho do buffer não foi alterado: {error}.",
    ),
    (Key::ShellTabProduction, "Produção"),
    (Key::ShellTabLibrary, "Biblioteca"),
    (Key::ShellTabSettings, "Configurações"),
    (Key::ShellTabMarketplace, "Marketplace"),
    (Key::ShellTabs, "Seções"),
    (
        Key::ShellAppearanceNotSaved,
        "Não foi possível salvar as configurações de aparência: {error}.",
    ),
    (
        Key::WorkspaceNotSaved,
        "Não foi possível salvar o layout da aba Produção, que vale até o Open Record \
         ser fechado: {reason}.",
    ),
];
