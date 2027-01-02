//! The Spanish table of the catalog, one neutral Spanish for Spain and Latin
//! America: "tú", opening question and exclamation marks, and « » quotation
//! marks without inner spaces.

use super::Key;

/// The tables of the language, one per area.
pub(super) const TABLES: &[&[(Key, &str)]] = &[
    TABLE,
    super::spanish_settings::TABLE,
    super::spanish_shell::TABLE,
    super::spanish_production::TABLE,
    super::spanish_audio::TABLE,
    super::spanish_search::TABLE,
    super::spanish_projectors::TABLE,
    super::spanish_recovery::TABLE,
    super::spanish_library::TABLE,
    super::spanish_marketplace::TABLE,
    super::spanish_indicators::TABLE,
    super::spanish_scenes::TABLE,
    super::spanish_inspector::TABLE,
    super::spanish_transform::TABLE,
    super::spanish_browser::TABLE,
    super::spanish_chat::TABLE,
    super::spanish_delay::TABLE,
    super::spanish_delay_control::TABLE,
    super::spanish_stats::TABLE,
    super::spanish_studio::TABLE,
    super::spanish_widgets::TABLE,
    super::spanish_motion::TABLE,
    super::spanish_notices::TABLE,
    super::spanish_output::TABLE,
    super::spanish_plugins::TABLE,
    super::spanish_plugin_actions::TABLE,
    super::spanish_startup::TABLE,
    super::spanish_upkeep::TABLE,
    super::spanish_adaptive::TABLE,
    super::spanish_processing::TABLE,
    super::spanish_rail::TABLE,
    super::spanish_keys::TABLE,
    super::spanish_hotkeys::TABLE,
    super::spanish_causes::TABLE,
    super::spanish_destinations::TABLE,
    super::spanish_platforms::TABLE,
    super::spanish_backup::TABLE,
    super::spanish_other_programs::TABLE,
    super::spanish_import_report::TABLE,
    super::spanish_setting_controls::TABLE,
    super::spanish_card_effects::TABLE,
    super::spanish_controls::TABLE,
    super::spanish_effects::TABLE,
    super::spanish_inspect::TABLE,
    super::spanish_service::TABLE,
    super::spanish_software_encoding::TABLE,
    super::spanish_refusals::TABLE,
    super::spanish_transports::TABLE,
    super::spanish_panels::TABLE,
    super::spanish_inputs::TABLE,
    super::spanish_upload::TABLE,
    super::spanish_setup::TABLE,
    super::spanish_welcome::TABLE,
    super::spanish_source_recordings::TABLE,
    super::spanish_automation::TABLE,
    super::spanish_layers::TABLE,
];

/// The keys whose Spanish text is the English one: names and words
/// Spanish spells the same way. The catalog's tests check that every
/// other key differs from its English text.
#[cfg(test)]
pub(super) const SAME_AS_ENGLISH: &[Key] = &[
    Key::NamesExampleCanvas,
    Key::RoutingModeSimple,
    Key::PanCentreShort,
    Key::MixerAddPlugins,
    Key::SendPreEffects,
    Key::SendPre,
    Key::SendPost,
    Key::PatchPreEffectsGain,
    Key::PatchPreGain,
    Key::AutomationMacro,
    Key::AutomationVariables,
    Key::AutomationRunLine,
    Key::AutomationDb,
    Key::AutomationCheckVariable,
    Key::AutomationPc,
    Key::AutomationVariable,
    Key::ChatBadgeVip,
    Key::ChatCount,
    Key::ChatOutcome,
    Key::ChatTimeUtc,
    Key::PanelClips,
    Key::PanelChat,
    Key::PanelNotDrawnOne,
    Key::PanelPcCanvas,
    Key::DelayQuickSentence,
    Key::DestPluginName,
    Key::DestRegionGlobal,
    Key::DestWhyVideo,
    Key::FxQ,
    Key::FxOption,
    Key::FxDetector,
    Key::FxRms,
    Key::HotkeysSpoken,
    Key::ImportReportCount,
    Key::ImportReportCompatible,
    Key::ImportReportScript,
    Key::ImportReportRow,
    Key::IndicatorSpoken,
    Key::IndicatorJoin,
    Key::InspectMagenta,
    Key::InspectorBlendNormal,
    Key::InspectorGamma,
    Key::InspectorKnobName,
    Key::KeyNameCtrl,
    Key::KeyNameCmd,
    Key::KeyNameAlt,
    Key::KeyNameEsc,
    Key::LibraryZoom,
    Key::PairLine,
    Key::OtherChange,
    Key::PanelWindowTitle,
    Key::HotkeysPluginAction,
    Key::CategoryPlugins,
    Key::StreamNoteJoin,
    Key::ChannelDetail,
    Key::RailStatusLine,
    Key::RecoveryActionName,
    Key::SourceKindColor,
    Key::SourceKindPlugin,
    Key::MediaVideos,
    Key::MediaSoundOfFile,
    Key::SettingPartOf,
    Key::CategoryGeneral,
    Key::CategoryVideo,
    Key::CategoryAudio,
    Key::PageVersion,
    Key::AccountsKind,
    Key::PlatformVideo,
    Key::PlatformRegional,
    Key::AudioMono,
    Key::UpdateNo,
    Key::VideoRec709,
    Key::VideoRec601,
    Key::TitleBarBeta,
    Key::MarketplaceTitle,
    Key::MarketplaceWidgets,
    Key::SystemNoticeLine,
    Key::SystemSeverityError,
    Key::AppearanceMica,
    Key::SelectionPc,
    Key::ShellTabMarketplace,
    Key::SourceRecRunning,
    Key::StudioSettingsLine,
    Key::StudioKindStinger,
    Key::TransformX,
    Key::TransformY,
    Key::AlertKindRaid,
];

/// The keys of the first areas with their Spanish text: the Language section
/// and the Recording page.
const TABLE: &[(Key, &str)] = &[
    (Key::CommonSave, "Guardar"),
    (Key::CommonUseDefault, "Usar predeterminado"),
    (Key::LanguageSection, "Idioma"),
    (Key::LanguageTitle, "Idioma de la interfaz"),
    (Key::LanguageSystem, "Sistema"),
    (Key::LanguageFollowsSystem, "Sistema sigue el idioma de este equipo: {language}."),
    (
        Key::LanguageSystemUnsupported,
        "El idioma de este equipo aún no está disponible, así que Sistema usa el inglés.",
    ),
    (
        Key::LanguageSystemUnread,
        "Open Record no pudo leer el idioma de este equipo, así que Sistema usa el inglés.",
    ),
    (Key::LanguageNotSaved, "No se pudo guardar el idioma: {reason}."),
    (Key::RecordingTitle, "Grabación"),
    (
        Key::RecordingNoteMemory,
        "Dónde se guardan las grabaciones. Tu elección se olvida al cerrar Open Record.",
    ),
    (
        Key::RecordingFactCapture,
        "En Windows, se graba la escena en emisión; si no hay escena, la pantalla principal.",
    ),
    (
        Key::RecordingFactScene,
        "Se graba la escena en emisión; si no hay escena, la pantalla principal.",
    ),
    (
        Key::RecordingFactDisplay,
        "En este equipo se graba con el codificador por software: captura la pantalla principal, \
         sea cual sea el contenido de la escena.",
    ),
    (Key::FolderSection, "Carpeta"),
    (Key::FolderLabel, "Carpeta de grabaciones"),
    (Key::FolderReading, "Leyendo el ajuste de la carpeta…"),
    (Key::FolderNone, "Ninguna carpeta"),
    (
        Key::FolderDialogFailed,
        "No se pudo elegir una carpeta: la ventana de selección no se abrió.",
    ),
    (Key::FolderDefaultNotMade, "Esta carpeta se creará con tu primera grabación."),
    (Key::FolderChosenMissing, "No se encuentra esta carpeta. Si está en otro disco, conéctalo."),
    (Key::FolderChoose, "Elegir…"),
    (Key::FolderChooseDescription, "Elegir la carpeta de las grabaciones."),
    (
        Key::FolderResetDescription,
        if cfg!(target_os = "macos") {
            "Volver a grabar en Open Record, dentro de tu carpeta Películas."
        } else {
            "Volver a grabar en Open Record, dentro de tu carpeta Videos."
        },
    ),
    (Key::FolderOpen, "Abrir carpeta"),
    (Key::FolderOpenDescription, "Abrir la carpeta de grabaciones."),
    (Key::FolderPrompt, "Elegir"),
    (
        Key::FolderOriginOverride,
        "Definida para esta sesión por OPENRECORD_RECORDINGS_DIR (versión de depuración); tu \
         elección se aplicará cuando quites la variable.",
    ),
    (Key::FolderOriginChosen, "Elegida por ti."),
    (
        Key::FolderOriginDefault,
        if cfg!(target_os = "macos") {
            "Predeterminada: Open Record dentro de tu carpeta Películas."
        } else {
            "Predeterminada: Open Record dentro de tu carpeta Videos."
        },
    ),
    (
        Key::FolderOriginNoVideos,
        if cfg!(target_os = "macos") {
            "Este sistema no indica ninguna carpeta Películas. Elige una."
        } else {
            "Este sistema no indica ninguna carpeta Videos. Elige una."
        },
    ),
    (
        Key::FolderOriginUnreadable,
        "Elige una carpeta, o usa la predeterminada, para volver a guardar el ajuste.",
    ),
    (Key::FolderRefused, "No se pudo usar esa carpeta. {problem}"),
    (Key::FolderNotSavedDefault, "No se pudo guardar la carpeta predeterminada: {reason}."),
    (Key::FolderNotSavedChosen, "No se pudo guardar esa carpeta: {reason}."),
    (Key::FolderUnavailable, "En esta versión no se puede elegir la carpeta de grabaciones."),
    (
        Key::FolderProblemNoFolder,
        if cfg!(target_os = "macos") {
            "No hay carpeta Películas."
        } else {
            "No hay carpeta Videos."
        },
    ),
    (Key::FolderProblemSettingUnreadable, "No se puede leer el ajuste de la carpeta."),
    (Key::FolderProblemUnavailable, "La carpeta no está disponible."),
    (Key::FolderProblemNotAFolder, "Un archivo tiene el nombre de la carpeta."),
    (Key::FolderProblemDenied, "No tienes permiso para usar la carpeta."),
    (
        Key::FolderProblemProtected,
        "Windows protege esta carpeta. Permite el acceso de Open Record en Seguridad de Windows, \
         Controlar el acceso a la carpeta, o elige otra carpeta.",
    ),
    (Key::FolderProblemReadOnly, "La carpeta es de solo lectura."),
    (Key::FolderProblemFull, "El disco está lleno."),
    (Key::FolderProblemNotMade, "No se pudo crear la carpeta."),
    (Key::FolderProblemNotWritable, "No se puede escribir en la carpeta."),
    (Key::NamesSection, "Nombres de archivo"),
    (Key::NamesField, "Modelo de nombre de archivo"),
    (
        Key::NamesHelp,
        "Usa {date}, {time}, {canvas}, {scene} y {counter}. Un nombre ya usado recibe un número; \
         ningún archivo se sobrescribe.",
    ),
    (Key::NamesReading, "Leyendo el modelo de nombre de archivo…"),
    (Key::NamesSaved, "Guardado. La próxima grabación se llamará según este modelo."),
    (Key::NamesExample, "Por ejemplo: {name}"),
    (Key::NamesExampleCanvas, "PC"),
    (Key::NamesExampleScene, "Juego"),
    (Key::NamesNotSaved, "No se pudo guardar el modelo: {reason}."),
    (Key::NamesUnavailable, "En esta versión no se pueden guardar modelos de nombre de archivo."),
    (Key::TemplateEmpty, "Escribe un modelo de nombre de archivo."),
    (Key::TemplateTooLong, "Usa 100 caracteres como máximo."),
    (Key::TemplateForbiddenCharacter, "Quita estos caracteres: / \\ : * ? \" < > |."),
    (Key::TemplateControlCharacter, "Quita los caracteres de control."),
    (Key::TemplateUnmatchedBrace, "Cierra cada llave, o escribe {{ o }}."),
    (Key::TemplateUnknownToken, "Usa solo {date}, {time}, {canvas}, {scene} y {counter}."),
    (Key::SpaceSection, "Espacio en disco"),
    (Key::SpaceWarnLabel, "Avisar de poco espacio por debajo de"),
    (Key::SpaceStopLabel, "Detener por debajo de"),
    (Key::SpaceWarnHelp, "La grabación avisa cuando queda menos de este espacio libre, en GB."),
    (
        Key::SpaceStopHelp,
        "La grabación se detiene, y no empieza, con menos de este espacio libre, en GB. Puede \
         detenerse antes si escribe rápido.",
    ),
    (Key::SpaceReading, "Leyendo los límites de espacio en disco…"),
    (Key::SpaceSaved, "Guardado. La próxima grabación usará estos límites."),
    (Key::SpaceNotANumber, "Escribe un número entero de GB."),
    (Key::SpaceStopTooLow, "El límite de parada debe ser de 1\u{a0}GB o más."),
    (
        Key::SpaceWarnNotAbove,
        "El aviso debe ser mayor que el límite de parada, para que llegue primero.",
    ),
    (Key::SpaceTooHigh, "Usa 1024\u{a0}GB o menos."),
    (
        Key::SpaceStopTooHigh,
        "El límite de parada debe ser menor de 1024\u{a0}GB, para que el aviso llegue primero.",
    ),
    (Key::SpaceUseDefaults, "Usar predeterminados"),
    (Key::SpaceNotSaved, "No se pudieron guardar los límites: {reason}."),
    (Key::OutputSection, "Salida"),
    (Key::OutputReading, "Leyendo los ajustes de salida…"),
    (Key::OutputContainerLabel, "Formato de grabación"),
    (
        Key::OutputContainerHelp,
        "MP4 clásico y MOV se completan al detener la grabación. Los demás formatos resisten un \
         cierre inesperado tal como están.",
    ),
    (Key::OutputWebmHelp, "WebM necesita imagen AV1 o VP9 y sonido Opus."),
    (Key::OutputSaved, "Guardado."),
    (Key::OutputNotSaved, "No se pudo guardar la elección: {reason}."),
    (Key::ReplaySection, "Búfer de repetición"),
    (Key::ReplaySecondsLabel, "Duración de la repetición, en segundos"),
    (Key::ReplaySecondsHelp, "Cuántos segundos contiene una repetición guardada, de 1 a 1200."),
    (Key::ReplayMemoryLabel, "Memoria de la repetición, en MB"),
    (
        Key::ReplayMemoryHelp,
        "La memoria máxima que usa la repetición, de 1 a 4096\u{a0}MB. 64\u{a0}MB contienen 15 \
         segundos hasta unos 30\u{a0}Mbit/s.",
    ),
    (
        Key::ReplayStreamOnly,
        "En este equipo, la repetición contiene lo que se transmite en vivo: una grabación sola no \
         la llena.",
    ),
    (Key::ClipsSection, "Clips guardados"),
    (Key::ClipLengths, "Clips más cortos"),
    (Key::ClipLengthsHelp, "Una duración por atajo. Cambia las teclas en Atajos."),
    (Key::ClipLengthLabel, "{shortcut} guarda los últimos (segundos)"),
    (
        Key::ClipLengthHelp,
        "De 1 a 1200 segundos. Un clip empieza en un fotograma clave, así que puede durar hasta \
         dos segundos más.",
    ),
    (Key::ClipTracks, "Pistas de audio de los clips"),
    (Key::ClipEveryTrack, "Todas las pistas grabadas"),
    (
        Key::ClipTracksHelp,
        "El sonido que se guarda en cada clip. Elige qué llega a cada pista en el mezclador.",
    ),
    (Key::ClipNoTrack, "Los clips no tienen sonido: no hay ninguna pista elegida."),
    (Key::ClipGame, "Mostrar el juego a pantalla completa"),
    (
        Key::ClipGameHelp,
        "Los clips muestran el juego o la aplicación que llena la pantalla. Mientras grabas o \
         transmites, muestran tu escena.",
    ),
    (Key::ClipNotice, "Mostrar un aviso sobre el juego"),
    (
        Key::ClipNoticeHelp,
        "Oculto mientras grabas o transmites. Un juego en pantalla completa exclusiva puede \
         taparlo.",
    ),
    (Key::ClipSound, "Reproducir un sonido"),
    (
        Key::ClipSoundHelp,
        "En silencio mientras grabas o transmites. Un clip guardado justo después puede \
         contenerlo.",
    ),
    (Key::ClipGames, "Juegos"),
    (Key::ClipWithGames, "Tener clips listos mientras haya un juego abierto"),
    (
        Key::ClipWithGamesHelp,
        "Los clips empiezan cuando un juego llena la pantalla y paran cuando se cierra. Si los \
         desactivas en Producción, seguirán así hasta que se cierre ese juego.",
    ),
    (Key::ClipGameFolders, "Una carpeta por juego"),
    (
        Key::ClipGameFoldersHelp,
        "Los clips llevan el nombre de su juego. Esto también los guarda en una carpeta con ese \
         nombre.",
    ),
    (Key::ClipPrograms, "Programas vistos a pantalla completa"),
    (
        Key::ClipProgramsHelp,
        "Corrige un nombre o desactiva lo que no es un juego. La lista se queda en este equipo.",
    ),
    (Key::ClipProgramsNone, "Ninguno por ahora. Aparecerán aquí cuando actives los clips."),
    (Key::ClipProgramName, "Nombre de {program}"),
    (Key::ClipProgramGame, "{program} es un juego"),
    (Key::ClipProgramForget, "Olvidar"),
    (Key::ClipProgramForgetName, "Olvidar {program}"),
    (Key::ClipProgramsNotKept, "No se pudo guardar la lista."),
    (Key::ClipLimit, "Limitar el espacio que ocupan los clips"),
    (Key::ClipOnDisk, "Guardar los clips largos en el disco"),
    (
        Key::ClipOnDiskHelp,
        "Los últimos momentos esperan en un archivo, en la carpeta del Retraso instantáneo, en \
         lugar de en la memoria: así se conserva entera una duración de varios minutos. Se escribe \
         en el disco todo el tiempo que los clips están activos. El archivo se borra al salir de \
         Open Record.",
    ),
    (Key::ClipOnDiskNow, "El archivo ocupa ahora {size}\u{a0}GB."),
    (
        Key::ClipLimitHelp,
        "Tras un aviso, los clips más antiguos van a la Papelera de reciclaje, donde ocupan disco \
         hasta que la vacíes. Los favoritos se quedan y no cuentan.",
    ),
    (Key::ClipLimitField, "Espacio para los clips, en GB"),
    (Key::ClipLimitFieldHelp, "Los clips guardados antes de esta versión no cuentan."),
    (Key::ClipLimitRange, "Escribe un número entero de 1 a 100\u{a0}000."),
    (Key::ClipCanvases, "Lienzo de los clips"),
    (
        Key::ClipCanvasesHelp,
        "Con ambos, un clip crea dos archivos, y los clips usan el doble de memoria y un segundo \
         codificador. El lienzo móvil muestra su escena, nunca el juego a pantalla completa.",
    ),
    (Key::ClipInBackground, "Seguir con los clips al cerrar la ventana"),
    (
        Key::ClipInBackgroundHelp,
        "Mientras haya clips listos, cerrar la ventana la oculta, salvo si grabas o transmites. El \
         icono junto al reloj la vuelve a abrir o cierra la aplicación.",
    ),
    (Key::ClipWithSystem, "Iniciar con Windows"),
    (Key::ClipWithSystemHelp, "La ventana queda oculta si los clips continúan sin ella."),
    (
        Key::ClipWithSystemRefused,
        "Desactivado en Windows. Vuelve a activarlo en Configuración > Aplicaciones > Inicio.",
    ),
    (Key::ClipWithSystemFailed, "Windows no permitió el cambio."),
    (Key::ClipsLabel, "Tener clips listos"),
    (Key::ClipsOff, "Al grabar o transmitir"),
    (Key::ClipsOn, "Siempre"),
    (
        Key::ClipsHelp,
        "Conserva los últimos momentos en memoria sin grabar. Pulsa {shortcut} para guardarlos.",
    ),
    (Key::ReplayNotANumber, "Escribe un número entero."),
    (Key::ReplaySecondsOutOfRange, "Usa de 1 a 1200 segundos."),
    (Key::ReplayMemoryOutOfRange, "Usa de 1 a 4096\u{a0}MB."),
    (Key::RemuxLabel, "Convertir las grabaciones terminadas"),
    (
        Key::RemuxHelp,
        "MP4 clásico copia cada grabación terminada en un MP4 clásico junto a ella, si hay espacio \
         en el disco. La grabación original se conserva.",
    ),
    (Key::RemuxOff, "No"),
    (Key::RemuxClassicMp4, "MP4 clásico"),
    (Key::SplitSection, "División en archivos"),
    (
        Key::SplitHelp,
        "Empieza un archivo nuevo al llegar a uno de los límites. Deja ambos vacíos para grabar un \
         solo archivo.",
    ),
    (Key::SplitMinutesLabel, "Archivo nuevo después de, en minutos"),
    (
        Key::SplitMinutesHelp,
        "Vacío para no limitar la duración, o de 1 a 1440 minutos, sin contar las pausas.",
    ),
    (Key::SplitSizeLabel, "Archivo nuevo después de, en MB"),
    (
        Key::SplitSizeHelp,
        "Vacío para no limitar el tamaño, o de 100 a 1048576\u{a0}MB. Un archivo lo supera un \
         poco.",
    ),
    (Key::SplitReading, "Leyendo la división en archivos…"),
    (Key::SplitNotANumber, "Escribe un número entero, o deja el campo vacío."),
    (Key::SplitMinutesOutOfRange, "Usa de 1 a 1440 minutos."),
    (Key::SplitSizeOutOfRange, "Usa de 100 a 1048576\u{a0}MB."),
    (Key::SplitTurnOff, "Desactivar"),
    (Key::SplitSaved, "Guardado."),
    (Key::SplitNotSaved, "No se pudo guardar la división en archivos: {reason}."),
];
