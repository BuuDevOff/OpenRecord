//! The Spanish texts of `english_shell.rs`.

use super::Key;

/// The keys of the frame with their Spanish text.
pub(super) const TABLE: &[(Key, &str)] = &[
    (Key::TitleBarAlpha, "alfa"),
    (Key::TitleBarBeta, "beta"),
    (Key::TitleBarDeveloperMode, "modo-desarrollador"),
    (Key::TitleBarMinimize, "Minimizar"),
    (Key::TitleBarMaximize, "Maximizar"),
    (Key::TitleBarRestore, "Restaurar"),
    (Key::TitleBarClose, "Cerrar"),
    (Key::MarketplaceTitle, "Marketplace"),
    (Key::MarketplaceSources, "Fuentes"),
    (Key::MarketplaceAudioEffects, "Efectos de audio"),
    (Key::MarketplaceWidgets, "Widgets"),
    (Key::MarketplaceDestinations, "Destinos"),
    (Key::MarketplaceThemes, "Temas"),
    (Key::MarketplacePlanned, "Las categorías en las que un registro clasificará los plugins:"),
    (Key::MarketplaceNoRegistry, "No hay ningún registro de plugins configurado"),
    (
        Key::MarketplaceNoRegistryBody,
        "Un registro es una lista de plugins en línea. No hay ninguno configurado en este equipo, \
         así que aquí no hay nada que explorar, buscar o actualizar.",
    ),
    (Key::MarketplaceCannotBrowse, "Esta versión no puede explorar un registro"),
    (
        Key::MarketplaceCannotBrowseBody,
        "Tu archivo plugin-trust.json indica un registro, pero esta versión no se conecta a \
         ninguno. No se le envió nada.",
    ),
    (
        Key::MarketplaceFromFile,
        "Puedes instalar un plugin que tengas en archivos desde Ajustes > Plugins.",
    ),
    (
        Key::MarketplaceRights,
        "Un plugin se ejecuta como un programa con tus permisos, o en un entorno aislado solo con \
         los permisos que pide. Open Record indica cuál de los dos, comprueba sus archivos y la \
         firma de su editor, y te pregunta antes de ejecutarlo.",
    ),
    (Key::MarketplaceOpenPlugins, "Abrir Ajustes > Plugins"),
    (Key::SystemTitle, "Sistema"),
    (
        Key::SystemIntro,
        "Lo que este equipo ofrece a Open Record. Donde falta algo, Open Record toma el siguiente \
         camino de la lista.",
    ),
    (Key::SystemChecking, "Comprobando este equipo…"),
    (Key::SystemNotWired, "Esta versión no comprueba el equipo."),
    (Key::SystemFound, "Encontrado"),
    (Key::SystemUsed, "En uso"),
    (Key::SystemCheckAgain, "Comprobar de nuevo"),
    (Key::SystemCheckingButton, "Comprobando…"),
    (Key::SystemAllPreferred, "Todo lo que prefiere Open Record está disponible."),
    (Key::SystemNoticeLine, "{severity}: {notice}"),
    (Key::SystemSeverityError, "Error"),
    (Key::SystemSeverityWarning, "Advertencia"),
    (Key::SystemSeverityNote, "Nota"),
    (Key::SystemAvailable, "Disponible"),
    (Key::SystemUnavailable, "No disponible"),
    (Key::SystemNotChecked, "No se comprueba en este sistema"),
    (Key::SystemNotUsed, "No se usa en este sistema"),
    (Key::SystemNone, "Ninguno"),
    (Key::SystemLabelOs, "Sistema operativo"),
    (Key::SystemOsUnread, "No se pudo leer"),
    (Key::SystemLabelAdapter, "Adaptador gráfico"),
    (Key::SystemAdaptersNone, "No se encontró ninguno"),
    (Key::SystemAdaptersUnlisted, "No se listan en este sistema"),
    (Key::SystemAdapterGb, "{count}\u{a0}GB de memoria de video"),
    (Key::SystemAdapterMb, "{count}\u{a0}MB de memoria de video"),
    (Key::SystemAdapterSoftware, "por software"),
    (
        Key::SystemDirect3dHardware,
        "Dispositivo de hardware, nivel de características {level}; {warp}",
    ),
    (Key::SystemDirect3dNoHardware, "Ningún dispositivo de hardware; {warp}"),
    (Key::SystemWarpAvailable, "rasterizador por software (WARP) disponible"),
    (Key::SystemWarpUnavailable, "sin rasterizador por software (WARP)"),
    (Key::SystemWarpUnknown, "rasterizador por software (WARP) sin comprobar"),
    (Key::SystemLabelNvenc, "Codificador NVIDIA"),
    (Key::SystemNvencPresent, "Controlador instalado, API NVENC {major}.{minor}"),
    (Key::SystemNvencTooOld, "Controlador demasiado antiguo, API NVENC {major}.{minor}"),
    (Key::SystemNvencAbsent, "Sin controlador NVIDIA"),
    (Key::SystemLabelTransparency, "Transparencia de las ventanas"),
    (Key::SystemLabelCapture, "Captura de pantalla"),
    (Key::SystemCaptureDuplication, "Desktop Duplication, solo pantallas"),
    (Key::SystemLabelDrawing, "Dibujo"),
    (Key::SystemRenderHardware, "Adaptador gráfico, Direct3D 11 en {level}"),
    (Key::SystemRenderWarp, "Rasterizador por software (WARP), más lento"),
    (Key::SystemLabelEncoder, "Codificador de video"),
    (Key::SystemEncoderSoftware, "Codificador por software"),
    (
        Key::SystemEncoderWindows,
        "Codificador H.264 de Windows, en la tarjeta gráfica si es posible",
    ),
    (Key::SystemEncoderOnOutput, "Se indica en la página Salida"),
    (Key::SystemLabelSurfaces, "Superficies de las ventanas"),
    (Key::SystemSurfacesGlass, "Cristal, como se define en Apariencia"),
    (Key::SystemSurfacesOpaque, "Se recomienda opaco: el sistema no puede mostrar el cristal"),
    (
        Key::SystemNoticeUnsupportedWindows,
        "Esta versión de Windows no es compatible. Open Record necesita Windows 10 o posterior.",
    ),
    (Key::SystemNoticeUnknownOs, "No se pudo leer la versión del sistema."),
    (Key::SystemNoticeNoVirtualCamera, "La cámara virtual necesita Windows 11."),
    (
        Key::SystemNoticeCaptureByDuplication,
        "Windows.Graphics.Capture no está disponible, así que las pantallas se capturan con \
         Desktop Duplication y las ventanas no se pueden capturar.",
    ),
    (Key::SystemNoticeNoScreenCapture, "No se encontró ninguna forma de capturar una pantalla."),
    (
        Key::SystemNoticeSoftwareRendering,
        "Ningún adaptador gráfico puede dibujar con Direct3D 11, así que dibuja el rasterizador \
         por software. Las vistas previas y las salidas irán lentas.",
    ),
    (
        Key::SystemNoticeSoftwareAdapter,
        "El adaptador gráfico predeterminado es por software. Instalar el controlador gráfico hace \
         que el dibujo sea más rápido.",
    ),
    (
        Key::SystemNoticeNoDirect3d11,
        "Direct3D 11 no está disponible, así que no se puede dibujar nada.",
    ),
    (
        Key::SystemNoticeNvencDriverTooOld,
        "El controlador NVIDIA es demasiado antiguo para el codificador NVIDIA. Actualízalo para \
         poder usar el codificador.",
    ),
    (
        Key::SystemNoticeSoftwareEncoding,
        "Los videos se codifican por software, lo que usa más CPU.",
    ),
    (
        Key::SystemNoticeOpaqueWindows,
        "El sistema no puede mostrar ventanas translúcidas. Aquí quedan bien las superficies \
         opacas, en Apariencia.",
    ),
    (Key::AppearanceThemeTitle, "Tema"),
    (Key::AppearanceDarkGlass, "Cristal oscuro"),
    (Key::AppearanceLightGlass, "Cristal claro"),
    (Key::AppearanceGlassTitle, "Cristal"),
    (
        Key::AppearanceHighContrast,
        "El contraste alto está activado en la configuración de este equipo, así que Open Record \
         dibuja colores opacos de contraste alto, sin luces, y los ajustes del cristal de abajo no \
         tienen efecto. Vuelven a aplicarse cuando lo desactives.",
    ),
    (
        Key::AppearanceNoTransparency,
        "Los efectos de transparencia están desactivados en la configuración de este equipo, así \
         que Open Record dibuja superficies opacas, y la opacidad y el desenfoque de abajo no \
         tienen efecto. Vuelven a aplicarse cuando actives los efectos.",
    ),
    (Key::AppearanceOpacity, "Opacidad de la ventana"),
    (Key::AppearanceOpacityCaption, "Cuánto se ve del escritorio a través de ella."),
    (Key::AppearanceBlur, "Desenfoque del fondo"),
    (Key::AppearanceBlurCaption, "Desenfoca lo que hay detrás de la ventana."),
    (Key::AppearanceLight, "Luz ambiental"),
    (Key::AppearanceLightCaption, "Luz de color y reflejos en los bordes."),
    (Key::AppearanceGlow, "Resplandor"),
    (Key::AppearanceGlowCaption, "Halo alrededor de los controles activos."),
    (Key::AppearanceMaterialTitle, "Material del desenfoque"),
    (
        Key::AppearanceMaterialCaption,
        "Acrílico desenfoca las ventanas; Mica toma el tono del fondo de pantalla.",
    ),
    (Key::AppearanceAcrylic, "Acrílico"),
    (Key::AppearanceMica, "Mica"),
    (Key::AppearanceOpaque, "Modo opaco"),
    (Key::AppearanceOpaqueCaption, "Superficies sólidas en lugar de cristal."),
    (Key::AppearanceOpaqueCanvases, "Lienzos opacos"),
    (Key::AppearanceOpaqueCanvasesCaption, "Las vistas previas nunca muestran el escritorio."),
    (Key::AppearancePointerLight, "Luz del puntero"),
    (Key::AppearancePointerLightCaption, "El cristal capta la luz del puntero."),
    (Key::AppearanceDisplayTitle, "Pantalla"),
    (Key::AppearanceScaleTitle, "Escala de la interfaz"),
    (
        Key::AppearanceScaleCaption,
        "Cambia el tamaño del texto y los controles hasta donde lo permite la ventana.",
    ),
    (Key::AppearanceMotionTitle, "Animaciones"),
    (Key::AppearanceMotionCaption, "Sistema sigue el ajuste de animaciones de este equipo."),
    (Key::AppearanceMotionCaptionUnread, "Aquí no se lee el ajuste de animaciones de este equipo."),
    (Key::AppearanceMotionSystem, "Sistema"),
    (Key::AppearanceMotionFull, "Completas"),
    (Key::AppearanceMotionReduced, "Reducidas"),
    (Key::AppearancePreviewQualityTitle, "Calidad de la vista previa"),
    (
        Key::AppearancePreviewQualityCaption,
        "Si es más baja, se dibujan menos píxeles en la vista previa.",
    ),
    (Key::PreviewQualityFull, "Completa"),
    (Key::PreviewQualityBalanced, "Equilibrada"),
    (Key::PreviewQualityLow, "Baja"),
    (Key::AppearanceLayoutTitle, "Disposición"),
    (Key::AppearanceLayoutCaption, "Organiza la pestaña Producción al momento."),
    (Key::AppearanceLayoutDefault, "Predeterminada"),
    (Key::AppearanceLayoutPreview, "Prioridad a la vista previa"),
    (Key::AppearanceLayoutMixer, "Mezclador grande"),
    (
        Key::DisplayReadFailed,
        "No se pudieron leer los ajustes de pantalla, así que se usan los predeterminados: \
         {error}.",
    ),
    (Key::DisplaySaveFailed, "No se pudieron guardar los ajustes de pantalla: {error}."),
    (Key::MenuUnavailable, "No disponible: {reason}"),
    (Key::SelectionTitle, "Lienzos y pistas"),
    (Key::SelectionHelp, "Ambos graba dos archivos, uno por lienzo."),
    (Key::SelectionReading, "Leyendo lo que graban las grabaciones…"),
    (Key::SelectionCanvas, "Lienzo"),
    (Key::SelectionPc, "PC"),
    (Key::SelectionMobile, "Móvil"),
    (Key::SelectionBoth, "Ambos"),
    (Key::SelectionEveryTrack, "Todas las pistas"),
    (
        Key::SelectionEveryTrackHelp,
        "Todas las pistas que graba el enrutamiento de audio van a los archivos, también las que \
         se añadan después.",
    ),
    (Key::SelectionNoTrack, "No hay ninguna pista elegida: los archivos no tienen sonido."),
    (Key::SelectionNoRouting, "No se cargó el enrutamiento de audio: se graban todas las pistas."),
    (
        Key::SelectionPcOnly,
        "En este equipo se graba con el codificador por software, que solo graba el lienzo PC: \
         Ambos graba solo PC, y Móvil no se inicia.",
    ),
    (Key::SelectionSaved, "Guardado. La próxima grabación lo tendrá en cuenta."),
    (Key::SelectionNotSaved, "No se pudo guardar lo que graban las grabaciones: {reason}."),
    (Key::TextInputShow, "Mostrar"),
    (Key::TextInputHide, "Ocultar"),
    (Key::TextInputShowNamed, "Mostrar {name}"),
    (Key::TextInputHideNamed, "Ocultar {name}"),
    (Key::AudioDevicesRefusedTitle, "Lo que no puedes escuchar aquí"),
    (Key::AudioDevicesMeansOpening, "Abriendo…"),
    (Key::AudioDevicesBufferLabel, "Búfer"),
    (Key::AudioDevicesBufferName, "Búfer de {name}"),
    (Key::AudioDevicesMeansReconnecting, "Reconectando: su sonido se detuvo."),
    (Key::AudioDevicesMeansGone, "Sin conexión. Lo volverás a oír en cuanto regrese."),
    (
        Key::AudioDevicesMeansClosed,
        "Esta aplicación no está abierta. La volverás a oír cuando lo esté.",
    ),
    (
        Key::AudioDevicesBufferShared,
        "Funciona a {size}: otra entrada de Open Record ya tiene este dispositivo abierto a \
         {other}.",
    ),
    (Key::AudioDevicesBufferRefused, "No se puede elegir el tamaño del búfer: {reason}."),
    (Key::AudioDevicesInputNotOpen, "aún no abierta"),
    (Key::AudioDevicesProcessingWithEffects, "{processing}, con {effects} de efectos"),
    (
        Key::AudioDevicesLatency,
        "La oyes {total} más tarde: entrada {input}, procesamiento {processing}, salida {output}.",
    ),
    (
        Key::AudioDevicesLatencyAtLeast,
        "La oyes al menos {total} más tarde: entrada {input}, procesamiento {processing}; el \
         dispositivo donde escuchas no indica su búfer.",
    ),
    (
        Key::AudioDevicesInputLate,
        "Su búfer es más largo que la latencia del motor de audio, así que se oye como silencio.",
    ),
    (
        Key::AudioDevicesFeedbackLoopback,
        "graba el dispositivo donde escuchas, así que la oirías una y otra vez",
    ),
    (
        Key::AudioDevicesFeedbackSameDevice,
        "su micrófono está en el dispositivo donde escuchas, así que el sonido se acoplaría",
    ),
    (Key::AudioDevicesAnotherInput, "otra entrada"),
    (Key::AudioDevicesKeptOff, "No oyes {name}: {reason}."),
    (
        Key::AudioDevicesSharesOne,
        "{names} comparte una mezcla con ella, así que tampoco la oyes por esa mezcla.",
    ),
    (
        Key::AudioDevicesSharesMany,
        "{names} comparten una mezcla con ella, así que tampoco las oyes por esa mezcla.",
    ),
    (Key::AudioDevicesMonitorBuffer, "Reproduce con un búfer de {size}."),
    (Key::AudioDevicesMonitorNoBuffer, "Este dispositivo no indica el tamaño de su búfer."),
    (Key::AudioDevicesMonitorUnusable, "No se puede usar el dispositivo donde escuchas: {reason}."),
    (Key::AudioDevicesReadFailed, "No se pueden leer los dispositivos de audio: {error}."),
    (Key::AudioDevicesBufferNotChanged, "No se cambió el tamaño del búfer: {error}."),
    (Key::ShellTabProduction, "Producción"),
    (Key::ShellTabLibrary, "Biblioteca"),
    (Key::ShellTabSettings, "Ajustes"),
    (Key::ShellTabMarketplace, "Marketplace"),
    (Key::ShellTabs, "Secciones"),
    (Key::ShellAppearanceNotSaved, "No se pudieron guardar los ajustes de apariencia: {error}."),
    (
        Key::WorkspaceNotSaved,
        "No se pudo guardar la disposición de la pestaña Producción, que dura hasta cerrar Open \
         Record: {reason}.",
    ),
];
